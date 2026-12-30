//! Cross-process pin directory. Only dimensions and transient control flags go on disk.
#![forbid(unsafe_code)]
use muri::{Menu, Platform, Row};
#[cfg(feature = "capture")]
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

fn root() -> Option<PathBuf> {
    Some(crate::paths::config_dir()?.join("pin-sessions"))
}
pub(crate) fn menu(menu: Menu) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let point = muri::platform::current().cursor_position()?;
    muri::ContextMenu::new(menu)
        .on_click(move |id| {
            let _ = tx.send(id.as_str().to_owned());
        })
        .open_at(point, muri::Edge::Bottom)
        .ok()?;
    rx.try_recv().ok()
}

struct Entry {
    dir: PathBuf,
    size: String,
}
impl Entry {
    fn through(&self) -> bool {
        self.dir.join("through").exists()
    }
    fn send(&self, flag: &str) -> bool {
        File::create(self.dir.join(flag)).is_ok()
    }
    fn restore(&self) {
        if self.through() {
            self.send("restore");
        }
    }
}
fn entries(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with("session-")
            || !entry.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let dir = entry.path();
        let Ok(lock) = File::open(dir.join("live")) else {
            continue;
        };
        match lock.try_lock_shared() {
            Err(fs::TryLockError::WouldBlock) => {}
            Ok(()) => {
                drop(lock);
                // A crashed process releases its lease. Only remove known markers.
                for f in [
                    "size", "through", "focused", "restore", "enable", "reload", "close", "live",
                ] {
                    let _ = fs::remove_file(dir.join(f));
                }
                let _ = fs::remove_dir(dir);
                continue;
            }
            _ => continue,
        }
        if let Ok(size) = fs::read_to_string(dir.join("size")) {
            out.push(Entry { dir, size });
        }
    }
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}
fn live() -> Vec<Entry> {
    root().map_or_else(Vec::new, |p| entries(&p))
}
pub(crate) fn reload() {
    for p in live() {
        p.send("reload");
    }
}
pub fn manage_pins() {
    let pins: Vec<_> = live().into_iter().filter(|p| !p.size.is_empty()).collect();
    let mut m = Menu::new();
    for (i, p) in pins.iter().enumerate() {
        let on = p.through();
        let state = if on { " [穿透中]  取消穿透" } else { "" };
        m = m.row(
            Row::new(i.to_string())
                .label(format!("贴图 #{} · {}{state}", i + 1, p.size))
                .enabled(on),
        );
        if on {
            m = m.row(Row::new(format!("close-{i}")).label(format!(
                "关闭贴图 #{} · {}",
                i + 1,
                p.size
            )));
        }
    }
    if !pins.is_empty() {
        m = m.separator();
    }
    let choice = menu(
        m.row(
            Row::new("all")
                .label("一键恢复全部")
                .enabled(pins.iter().any(Entry::through)),
        ),
    );
    if let Some(id) = choice {
        apply(&pins, &id);
    }
}
fn apply(pins: &[Entry], id: &str) {
    if let Some(index) = id
        .strip_prefix("close-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        if let Some(p) = pins.get(index)
            && p.through()
        {
            p.send("close");
        }
        return;
    }
    for (i, p) in pins.iter().enumerate() {
        if id == "all" || id == i.to_string() {
            p.restore();
        }
    }
}
#[cfg(feature = "capture")]
pub(crate) struct Session {
    watcher: Option<notify::RecommendedWatcher>,
    changed: Arc<AtomicBool>,
    fallback: Cell<Instant>,
    _lease: File,
    dir: tempfile::TempDir,
}
#[cfg(feature = "capture")]
impl Session {
    pub fn new(size: String) -> Option<Self> {
        Self::open(&root()?, size)
    }
    pub(crate) fn open(root: &Path, size: String) -> Option<Self> {
        fs::create_dir_all(root).ok()?;
        let dir = tempfile::Builder::new()
            .prefix("session-")
            .tempdir_in(root)
            .ok()?;
        let lease = File::create(dir.path().join("starting")).ok()?;
        lease.try_lock().ok()?;
        fs::write(dir.path().join("size"), size).ok()?;
        fs::rename(dir.path().join("starting"), dir.path().join("live")).ok()?;
        // Check flags only on notification. Recover from dropped events or
        // unavailable filesystem notifications without losing the escape path.
        use notify::Watcher;
        let changed = Arc::new(AtomicBool::new(true));
        let signal = changed.clone();
        let watcher = notify::recommended_watcher(move |_: notify::Result<notify::Event>| {
            signal.store(true, Ordering::Release);
        })
        .and_then(|mut w| {
            w.watch(dir.path(), notify::RecursiveMode::NonRecursive)?;
            Ok(w)
        })
        .ok();
        Some(Self {
            watcher,
            changed,
            fallback: Cell::new(Instant::now()),
            _lease: lease,
            dir,
        })
    }
    pub fn pending(&self) -> bool {
        let now = Instant::now();
        if self.watcher.is_some()
            && !self.changed.swap(false, Ordering::AcqRel)
            && now < self.fallback.get()
        {
            return false;
        }
        self.fallback.set(now + Duration::from_secs(2));
        true
    }
    pub fn set(&self, name: &str, on: bool) -> bool {
        let file = self.dir.path().join(name);
        if on {
            File::create(file).is_ok()
        } else {
            fs::remove_file(file)
                .map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true)
        }
    }
    pub fn take(&self, name: &str) -> bool {
        let file = self.dir.path().join(name);
        file.exists() && fs::remove_file(file).is_ok()
    }
    pub fn dispatch(&self) {
        let pins = entries(self.dir.path().parent().unwrap());
        if pins
            .iter()
            .any(|p| !p.through() && p.dir.join("focused").exists() && p.send("enable"))
        {
            return;
        }
        for p in pins {
            p.restore();
        }
    }
    pub fn claim(&self) -> Result<Option<File>, ()> {
        let f = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.path().parent().unwrap().join("shortcut.lock"))
            .map_err(|_| ())?;
        match f.try_lock() {
            Ok(()) => Ok(Some(f)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            _ => Err(()),
        }
    }
}
#[cfg(all(test, feature = "capture"))]
#[test]
fn pin_routing_and_handoff() {
    let root = tempfile::tempdir().unwrap();
    let open = |size: &str| Session::open(root.path(), size.into()).unwrap();
    let a = open("300×200");
    let b = open("40×40");
    let editor = open("");
    assert_eq!(entries(root.path()).len(), 3);
    let owner = a.claim().unwrap().unwrap();
    assert!(b.claim().unwrap().is_none());
    a.set("through", true);
    b.set("through", true);
    editor.set("focused", true);
    a.dispatch();
    assert!(editor.take("enable"));
    assert!(!a.take("restore"));
    drop(editor);
    b.set("through", false);
    b.set("focused", true);
    a.dispatch();
    assert!(b.take("enable"));
    assert!(!a.take("restore"));
    b.set("through", true);
    let mut active = entries(root.path());
    active.retain(|p| p.size == "40×40");
    apply(&active, "close-0");
    assert!(b.take("close") && !a.take("close"));
    b.set("through", false);
    apply(&active, "close-0");
    assert!(!b.take("close"));
    b.set("through", true);
    active[0].restore();
    assert!(b.take("restore") && !a.take("restore"));
    a.dispatch();
    assert!(a.take("restore") && b.take("restore"));
    drop(owner);
    drop(a);
    assert!(b.claim().unwrap().is_some());
    assert_eq!(entries(root.path()).len(), 1);
}
