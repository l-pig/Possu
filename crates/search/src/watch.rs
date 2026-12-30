//! Debounced directory events shared by portable and native-index fallback scans.
use notify::Watcher;
use std::{collections::HashSet, path::PathBuf, sync::mpsc, thread, time::Duration};

pub struct Subscription {
    _watcher: notify::RecommendedWatcher,
    pub incomplete: bool,
}

impl Subscription {
    /// The callback receives unique paths and a flag for lost events.
    pub fn start(
        roots: &[(PathBuf, bool)],
        home_only: bool,
        mut on_change: impl FnMut(HashSet<PathBuf>, bool) + Send + 'static,
    ) -> Option<Self> {
        let (send, recv) = mpsc::sync_channel(32768);
        let overflow = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lost = overflow.clone();
        let mut watcher = notify::recommended_watcher(move |event| {
            if send.try_send(event).is_err() {
                lost.store(true, std::sync::atomic::Ordering::Release);
            }
        })
        .ok()?;
        let mut incomplete = false;
        let mut any = false;
        for (p, menu) in roots {
            let ok = watcher
                .watch(
                    p,
                    if home_only && !menu {
                        notify::RecursiveMode::NonRecursive
                    } else {
                        notify::RecursiveMode::Recursive
                    },
                )
                .is_ok();
            any |= ok;
            incomplete |= !ok;
        }
        if !any {
            return None;
        }

        thread::spawn(move || {
            while let Ok(first) = recv.recv() {
                thread::sleep(Duration::from_millis(400));
                let mut full = overflow.swap(false, std::sync::atomic::Ordering::AcqRel);
                let mut paths = std::collections::HashSet::new();
                for event in std::iter::once(first).chain(recv.try_iter().take(32768)) {
                    match event {
                        Ok(event) if !event.need_rescan() && !event.paths.is_empty() => {
                            paths.extend(event.paths)
                        }
                        _ => full = true,
                    }
                }
                on_change(paths, full);
            }
        });
        Some(Self {
            _watcher: watcher,
            incomplete,
        })
    }
}

#[test]
fn live_notifications() {
    use super::{Filter, Index};
    use std::time::Instant;
    let root = std::env::temp_dir().join(format!("possu-events-{}", std::process::id()));
    let sub = root.join("nested");
    std::fs::create_dir_all(&sub).unwrap();
    let mut c = Index::directories(vec![(root.clone(), false)], vec![]);
    while c.scanning() {
        c.step();
    }
    let (send, recv) = mpsc::channel();
    let watcher = Subscription::start(&[(root.clone(), false)], false, move |paths, _| {
        let _ = send.send(paths);
    })
    .unwrap();
    assert!(!watcher.incomplete);
    let file = sub.join("sample.txt");
    for present in [true, false] {
        if present {
            std::fs::write(&file, []).unwrap();
        } else {
            std::fs::remove_file(&file).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let event = recv
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if event.contains(&file) {
                assert!(c.changed(event.into_iter().collect()));
                break;
            }
        }
        assert_eq!(
            c.find("sample", Filter::All, &Default::default(), 0)
                .entries
                .len(),
            usize::from(present)
        );
    }
    drop(watcher);
    std::fs::remove_dir_all(root).unwrap();
}
