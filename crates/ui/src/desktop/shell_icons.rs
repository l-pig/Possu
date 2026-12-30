//! Resolve just the current result page on a dedicated icon worker.
use super::AppHandle;
use super::{Entry, Kind};
use cpui::Bitmap as Pixels;
use possu_core::shell::{ICON_SIDE as SIDE, IconKey as Key};
fn local_icon(path: &std::path::Path, index: i32) -> Option<Vec<u8>> {
    let ext = path.extension()?;
    let file = possu_platform::metadata::open_program(path)?;
    if ext.eq_ignore_ascii_case("ico") && index == 0 {
        crate::executable_icon::standalone(file)
    } else if ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("dll") {
        crate::executable_icon::indexed(file, index)
    } else {
        None
    }
}
fn load(key: &Key) -> Option<Vec<u8>> {
    if let Key::App(path) = key {
        // Stay on local, available files. Shell shortcuts may override the target icon.
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            && let Some(file) = possu_platform::metadata::open_program(path)
            && let Some(rgba) = crate::executable_icon::load(file)
        {
            return Some(rgba);
        }
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && possu_platform::metadata::open_local(path).is_some()
            && let Some((target, index)) = possu_core::shell::icon_location(path)
            && let Some(rgba) = local_icon(&target, index)
        {
            return Some(rgba);
        }
    }
    #[cfg(feature = "native-extras")]
    {
        possu_platform::icons::load(key)
    }
    #[cfg(not(feature = "native-extras"))]
    {
        None
    }
}
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
const LIMIT: usize = 96;

fn icon_key(e: &Entry) -> Key {
    // Shell shortcut icons are path-specific, even for folders and documents.
    if e.is_shortcut() {
        return Key::App(e.path.clone());
    }
    match e.kind {
        Kind::Folder => Key::Folder,
        Kind::App => Key::App(e.path.clone()),
        Kind::File => Key::File(e.path.extension().unwrap_or_default().to_ascii_lowercase()),
    }
}

#[derive(Default)]
pub(super) struct Cache {
    icons: HashMap<Key, Option<Pixels>>,
    worker: Option<mpsc::SyncSender<()>>,
    pending: Arc<Mutex<(u64, Vec<Key>)>>,
    generation: Arc<AtomicU64>,
}

impl Cache {
    pub fn get(&self, e: &Entry) -> Option<&Pixels> {
        self.icons.get(&icon_key(e))?.as_ref()
    }
    pub fn generic_file(&self, e: &Entry) -> bool {
        e.kind == Kind::File && matches!(self.icons.get(&icon_key(e)), Some(None))
    }
    pub fn request(&mut self, entries: &[Entry], handle: &AppHandle) {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let mut page = HashSet::new();
        let missing: Vec<_> = entries
            .iter()
            .map(icon_key)
            .filter(|k| page.insert(k.clone()) && !self.icons.contains_key(k))
            .collect();
        if missing.is_empty() {
            return;
        }
        if self.icons.len() + missing.len() > LIMIT {
            self.icons.retain(|key, _| page.contains(key));
        }
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let pending = self.pending.clone();
            let handle = handle.clone();
            let current = self.generation.clone();
            let spawned = std::thread::Builder::new()
                .name("possu-icons".into())
                .spawn(move || {
                    // An unassociated type often gets the same blank document
                    // as an extensionless file. Keep the type label in that case.
                    let generic = std::cell::OnceCell::new();
                    while rx.recv().is_ok() {
                        let (version, keys) = std::mem::take(&mut *pending.lock().unwrap());
                        for key in keys {
                            if current.load(Ordering::Relaxed) != version {
                                break;
                            }
                            let mut rgba = load(&key);
                            if matches!(&key, Key::File(ext) if !ext.is_empty())
                                && rgba.as_ref()
                                    == generic
                                        .get_or_init(|| load(&Key::File(OsString::new())))
                                        .as_ref()
                            {
                                rgba = None;
                            }
                            let token = current.clone();
                            handle.update(move |s, _| {
                                let cache = &mut s.shell_icons;
                                if !Arc::ptr_eq(&token, &cache.generation)
                                    || token.load(Ordering::Relaxed) != version
                                {
                                    return;
                                }
                                let value =
                                    rgba.and_then(|bytes| Pixels::from_rgba(SIDE, SIDE, bytes));
                                cache.icons.insert(key, value);
                            });
                        }
                    }
                });
            if spawned.is_err() {
                return;
            }
            self.worker = Some(tx);
        }
        if let Some(tx) = &self.worker {
            // Replace obsolete pages even when a slow Shell lookup is in progress.
            *self.pending.lock().unwrap() = (generation, missing);
            let _ = tx.try_send(());
        }
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn icon_keys() {
    let key = |path: &str| icon_key(&Entry::new(path.into(), Kind::File));
    assert_eq!(key("a.TXT"), key("b.txt"));
    assert_ne!(key("a.TXT"), key("b.pdf"));
}
