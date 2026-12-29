use super::*;
use possu_search::{Catalog, Matches, ntfs::Volumes};
use std::{
    collections::HashSet,
    sync::mpsc,
    time::{Duration, Instant},
};

fn drives() -> Vec<(PathBuf, bool)> {
    possu_platform::shell::fixed_drives()
        .into_iter()
        .map(|p| (p, false))
        .collect()
}

const SEARCH_IDLE: Duration = Duration::from_secs(10);
const HIDDEN_IDLE: Duration = Duration::from_secs(3);
const BACKGROUND_IDLE: Duration = Duration::from_secs(60);

pub(super) struct Query {
    release: bool,
    home_only: bool,
    seq: u64,
    text: String,
    filter: Filter,
    pinned: HashSet<PathBuf>,
    page: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Start {
    Home,
    Restore,
    Rebuild,
}
pub(super) enum Request {
    Rebuild(
        Vec<(PathBuf, bool)>,
        Vec<String>,
        Vec<(PathBuf, bool)>,
        Start,
    ),
    Changed(Vec<PathBuf>),
    Search(Query),
    Pause(u64, Option<Duration>, u64),
}

impl Launcher {
    fn release_after_search(&self) -> bool {
        self.low_memory && self.prefs.release_search && !self.prefs.manual
    }
    pub(super) fn hide(&mut self) {
        self.hide_epoch = self.hide_epoch.wrapping_add(1);
        if let Some(worker) = &self.worker {
            let delay = if self.low_memory && !self.prefs.manual {
                self.prefs.release_search.then_some(HIDDEN_IDLE)
            } else {
                self.prefs.unload_idle.then_some(BACKGROUND_IDLE)
            };
            let _ = worker.send(Request::Pause(self.seq, delay, self.hide_epoch));
        }
        self.handle.hide();
    }
    pub(super) fn refresh(&mut self) {
        if crate::visual() {
            return;
        }
        self.roots = if self.prefs.manual {
            default_roots()
        } else {
            drives()
        };
        let (roots, rules) = self.scan_options();
        self.shell_icons = Default::default();
        self.ntfs.clear();
        self.restored.clear();
        self.journal_only.clear();
        let initial = self.worker.is_none();
        if self.worker.is_none() {
            let (send, recv) = mpsc::channel();
            let handle = self.handle.clone();
            thread::spawn(move || run(handle, recv));
            self.worker = Some(send);
        }
        self.index_asleep = false;
        self.deferred = initial && self.low_memory && !self.prefs.manual && !roots.is_empty();
        self.loading = true;
        self.counts.clear();
        let _ = self.worker.as_ref().unwrap().send(Request::Rebuild(
            roots,
            rules,
            if self.prefs.manual {
                self.scan_options().0
            } else {
                default_roots()
            },
            if self.deferred {
                Start::Home
            } else if initial {
                Start::Restore
            } else {
                Start::Rebuild
            },
        ));
        self.search();
    }

    pub(super) fn search(&mut self) {
        self.request_page(0);
    }
    pub(super) fn request_page(&mut self, page: usize) {
        self.seq += 1;
        self.page = page;
        self.selected = 0;
        self.failed = false;
        self.hits.clear();
        if self.command_count() > 0 {
            self.preview = false;
        }
        self.matches = [0; 4];
        self.query_error = None;
        self.search_mode = SearchMode::Text;
        let filter = TABS[self.tab].1;
        let needs_full = !self.query.text.trim().is_empty() || !self.pinned.is_empty();
        if self.index_asleep {
            self.index_asleep = false;
            self.deferred = self.release_after_search() && !needs_full;
            self.loading = true;
            self.scan_ms = None;
            self.counts.clear();
        } else if self.deferred && needs_full {
            self.deferred = false;
            self.loading = true;
            self.scan_ms = None;
            self.counts.clear();
            self.start_watch(&[]);
        }
        if let Some(send) = &self.worker {
            self.searching = send
                .send(Request::Search(Query {
                    release: self.release_after_search(),
                    home_only: self.deferred,
                    seq: self.seq,
                    text: self.query.text.clone(),
                    filter,
                    pinned: self.pinned.clone(),
                    page,
                }))
                .is_ok();
        }
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            let found = self
                .fixture
                .find(&self.query.text, filter, &self.pinned, page);
            self.apply_results(found);
        }
    }
    fn apply_results(&mut self, found: Matches) {
        let current = self.selected_hit().map(|&i| &self.entries[i]);
        let pos = current.and_then(|e| found.entries.iter().position(|f| f.path == e.path));
        let same = pos.is_some_and(|i| {
            current.is_some_and(|e| {
                e.modified == found.entries[i].modified && e.bytes == found.entries[i].bytes
            })
        });
        let commands = self.command_count();
        if self.selected >= commands {
            self.selected = pos.map_or(0, |i| i + commands);
        }
        self.query_error = found.error;
        self.search_mode = found.mode;
        self.entries = found.entries;
        if !crate::visual() {
            self.shell_icons.request(&self.entries, &self.handle);
        }
        self.hits = (0..self.entries.len()).collect();
        self.matches = found.counts;
        self.searching = false;
        if !same {
            self.update_preview();
        }
    }
}

// A hidden launcher may have stopped requesting results during a build.
// Wait for traversal and checkpointing to finish before retiring the UI.
fn standby_when_ready(handle: &AppHandle, pending: &mut Option<u64>) {
    if let Some(epoch) = pending.take() {
        handle.update(move |s, _| {
            if s.hide_epoch == epoch {
                s.loading = false;
                s.schedule_standby();
            }
        });
    }
}

// The worker exclusively owns the catalog. Drain pending edits before ranking,
// and publish partial results at intervals while discovering directories.
fn run(handle: AppHandle, recv: mpsc::Receiver<Request>) {
    let _com = links::Apartment::init();
    let mut catalog = Catalog::default();
    let mut volumes = Volumes::default();
    let cache = possu_search::ntfs::location();
    let mut last_poll = Instant::now();
    let mut roots = Vec::new();
    let mut current = None;
    let interval = Duration::from_millis(750);
    let mut query = None;
    let mut started = Instant::now();
    let mut last = started;
    let mut dirty = false;
    let mut scan_time = None;
    let mut release_at: Option<(Instant, u64)> = None;
    let mut home_only = false;
    let mut trim_startup = false;
    let mut home_watch = Vec::new();
    let mut suspended = false;
    let mut pending_hide = None;
    let mut saved_rules = Vec::new();
    let mut saved_home = Vec::new();
    loop {
        let first = if catalog.scanning() || volumes.building() {
            None
        } else if dirty || volumes.active() {
            let mut wait = if dirty {
                Duration::from_millis(600).saturating_sub(last.elapsed())
            } else {
                interval
            };
            if volumes.active() {
                wait = wait.min(interval.saturating_sub(last_poll.elapsed()));
            }
            match recv.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            let Ok(msg) = recv.recv() else { return };
            Some(msg)
        };
        let mut immediate = false;
        let mut paths = Vec::new();
        let mut reload = None;
        for msg in first.into_iter().chain(recv.try_iter()) {
            match msg {
                Request::Rebuild(new_roots, mut rules, home, initial) => {
                    roots = new_roots;
                    if let Some(path) = &cache {
                        rules.push(format!(
                            "{}/",
                            path.to_string_lossy().replace('\\', "/").to_lowercase()
                        ));
                    }
                    saved_rules = rules;
                    saved_home = home;
                    home_only = initial == Start::Home;
                    trim_startup = home_only;
                    reload = Some(initial);
                    suspended = false;
                    pending_hide = None;
                    release_at = None;
                    paths.clear();
                    query = None;
                }
                Request::Pause(seq, delay, epoch) => {
                    pending_hide = Some(epoch);
                    query = None;
                    release_at = delay.map(|d| (Instant::now() + d, seq));
                }
                Request::Changed(batch) => paths.extend(batch),
                Request::Search(q) => {
                    pending_hide = None;
                    release_at = None;
                    if home_only && !q.home_only {
                        home_only = false;
                        reload = Some(Start::Restore);
                    }
                    query = Some(q);
                    immediate = true;
                }
            }
        }
        if suspended {
            let Some(q) = &query else {
                standby_when_ready(&handle, &mut pending_hide);
                continue;
            };
            suspended = false;
            home_only = q.home_only;
            reload = Some(if home_only {
                Start::Home
            } else {
                Start::Restore
            });
        }
        if let Some(mode) = reload {
            current = None;
            started = Instant::now();
            scan_time = None;
            catalog = Catalog::new(roots.clone(), saved_rules.clone());
            if home_only {
                volumes = Volumes::default();
                home_watch = catalog.limit_to_home(&saved_home);
            } else {
                if std::mem::take(&mut trim_startup) {
                    // Once, at the transition from the low-memory startup UI
                    // to the first full index. Never trim on each keystroke,
                    // subsequent restores, or when statistics are sampled.
                    // Windows may page cold code back in. This does not free
                    // private allocations or set a working-set limit.
                    possu_platform::process::trim_working_set();
                }
                volumes = Volumes::start(&mut catalog);
                if mode == Start::Restore
                    && let Some(path) = &cache
                {
                    volumes.restore(&mut catalog, path);
                }
                catalog.set_home(saved_home.clone());
            }
            dirty = true;
        }
        let ntfs = volumes.roots();
        if current.as_ref() != Some(&ntfs) {
            current = Some(ntfs.clone());
            let fallback: Vec<_> = if home_only {
                home_watch.clone()
            } else {
                roots
                    .iter()
                    .filter(|(p, _)| !ntfs.contains(p))
                    .cloned()
                    .collect()
            };
            let all = roots.clone();
            let selected = ntfs.clone();
            let restored = volumes.restored();
            let journal_only = volumes.unprivileged();
            handle.update(move |s, _| {
                if s.deferred == home_only && s.scan_options().0 == all {
                    s.ntfs = selected;
                    s.restored = restored;
                    s.journal_only = journal_only;
                    s.start_watch(&fallback);
                }
            });
        }
        paths.retain(|p| !ntfs.iter().any(|v| p.starts_with(v)));
        if !paths.is_empty() {
            dirty |= catalog.changed(paths);
        }
        if volumes.active() && last_poll.elapsed() >= interval {
            dirty |= volumes.poll(&mut catalog);
            last_poll = Instant::now();
        }
        let slice = Instant::now();
        if catalog.scanning() || volumes.building() {
            while slice.elapsed() < Duration::from_millis(20) {
                if volumes.building() {
                    volumes.step(&mut catalog);
                } else if catalog.scanning() {
                    volumes.scan_step(&mut catalog);
                } else {
                    break;
                }
            }
            dirty = true;
            immediate |= !catalog.scanning() && !volumes.building();
        }
        if dirty && !catalog.scanning() && !volumes.building() {
            catalog.compact_index();
        }
        if !catalog.scanning() && !volumes.building() && scan_time.is_none() {
            let ms = started.elapsed().as_millis();
            scan_time = Some(ms);
            eprintln!(
                "Possu index: {} USN volumes, {} directory roots, {} entries in {} ms, {} restored",
                volumes.roots().len(),
                roots.len() - volumes.roots().len(),
                catalog.counts().values().sum::<usize>(),
                ms,
                volumes.restored().len()
            );
        }
        if let Some(path) = &cache
            && !volumes.building()
            && !catalog.scanning()
        {
            volumes.checkpoint(&catalog, path);
            standby_when_ready(&handle, &mut pending_hide);
            if let Some((deadline, seq)) = release_at
                && Instant::now() >= deadline
                && !immediate
                && volumes.can_unload(roots.len(), path)
            {
                // The worker blocks on recv until search or an explicit rebuild.
                // Restore validates each journal and replays missed USN changes.
                catalog = Catalog::default();
                volumes = Volumes::default();
                // The UI owns its result page, including paths used by open and preview.
                // Do not keep polling the journal or re-run the old query after release.
                query = None;
                suspended = true;
                eprintln!("Possu index: released idle catalog");
                handle.update(move |s, _| {
                    if s.seq == seq {
                        s.index_asleep = true;
                        s.loading = false;
                    }
                });
                release_at = None;
                dirty = false;
                continue;
            }
        }
        let Some(q) = &query else {
            catalog.trim_views(&mut volumes);
            if !volumes.building() && !catalog.scanning() {
                standby_when_ready(&handle, &mut pending_hide);
            }
            dirty = false;
            continue;
        };
        if !immediate && (!dirty || last.elapsed() < Duration::from_millis(600)) {
            // A checkpoint can touch every volume without changing a result.
            catalog.trim_views(&mut volumes);
            continue;
        }
        let loading = catalog.scanning() || volumes.building();
        let duration = scan_time.unwrap_or_default();
        let counts = catalog.counts();
        let seq = q.seq;
        let now = Instant::now();
        let found = catalog.find(&q.text, q.filter, &q.pinned, q.page);
        catalog.trim_views(&mut volumes);
        let elapsed = now.elapsed().as_millis();
        last = Instant::now();
        if q.release && !home_only && !loading {
            // Background file changes should not extend the user's idle timeout.
            release_at.get_or_insert((last + SEARCH_IDLE, seq));
        }
        let changed = dirty;
        dirty = false;
        handle.update(move |s, tx| {
            if seq != s.seq {
                return;
            }
            if s.loading && !loading {
                s.scan_ms = Some(duration);
            }
            s.loading = loading;
            s.counts = counts;
            if changed || s.updated.is_empty() {
                s.updated = system::clock();
            }
            if s.clips.active {
                return;
            }
            if s.page > 0
                && (found.entries.is_empty() || found.counts.iter().filter(|&&n| n > 0).count() > 1)
            {
                s.search();
                return;
            }
            let preview = s.preview;
            s.elapsed = elapsed;
            s.apply_results(found);
            if preview != s.preview && s.settings.is_none() {
                s.sync_size(tx);
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires installed Edge desktop and Start Menu shortcuts and local snapshots"]
    fn edge_launchers_on_this_pc() {
        let _com = links::Apartment::init().unwrap();
        let home = default_roots();
        let shortcuts: Vec<_> = home
            .iter()
            .map(|(p, _)| p.join("Microsoft Edge.lnk"))
            .filter(|p| p.is_file())
            .collect();
        assert!(shortcuts.len() >= 2);
        let targets: HashSet<_> = shortcuts
            .iter()
            .map(|p| links::target(p).unwrap())
            .collect();
        assert_eq!(targets.len(), 1);
        let exe = targets.iter().next().unwrap();
        let verify = |c: &mut Catalog, mode: &str| {
            for text in ["*dge", "*eege"] {
                let first = c.find(text, Filter::All, &Default::default(), 0);
                let pos = first.entries.iter().position(|e| {
                    e.name.eq_ignore_ascii_case("Microsoft Edge")
                        || e.path.as_os_str().eq_ignore_ascii_case(exe.as_os_str())
                });
                eprintln!(
                    "{mode} overview {text} Edge index {pos:?} counts {:?}",
                    first.counts
                );
                assert!(pos.is_some(), "{mode} {text}");
            }
            for text in [
                "",
                "Microsoft Edge",
                "edge",
                "*dge",
                "*eege",
                "*d?e",
                r"re:edge$",
            ] {
                let mut count = 0;
                let mut page = 0;
                loop {
                    let results = c.find(text, Filter::Type(Kind::App), &Default::default(), page);
                    count += results
                        .entries
                        .iter()
                        // "edge" also matches msedge.exe directly. Count the
                        // executable and any same-named links across all pages.
                        .filter(|e| {
                            e.name.eq_ignore_ascii_case("Microsoft Edge")
                                || e.path.as_os_str().eq_ignore_ascii_case(exe.as_os_str())
                        })
                        .count();
                    page += 1;
                    if page * PAGE_SIZE >= results.counts[1] {
                        break;
                    }
                }
                eprintln!("{mode} query={text:?} Microsoft Edge entries={count}");
                assert_eq!(count, 1);
            }
            let pinned = HashSet::from([shortcuts[0].clone()]);
            let found = c.find("", Filter::All, &pinned, 0);
            assert_eq!(found.entries[0].path, shortcuts[0]);
        };
        let mut c = Catalog::new(drives(), vec![]);
        c.limit_to_home(&home);
        while c.scanning() {
            c.step();
        }
        verify(&mut c, "startup");
        let base = possu_search::ntfs::location().unwrap();
        let mut c = Catalog::new(
            drives(),
            vec![format!(
                "{}/",
                base.to_string_lossy().replace('\\', "/").to_lowercase()
            )],
        );
        let mut vs = Volumes::start(&mut c);
        vs.restore(&mut c, &base);
        assert!(!vs.restored().is_empty());
        c.set_home(home);
        while c.scanning() {
            c.step();
        }
        verify(&mut c, "restored");
    }
    #[test]
    #[ignore = "reads local snapshots and measures index-only memory without a UI"]
    fn measure_index_memory() {
        let _com = links::Apartment::init();
        let base = possu_search::ntfs::location().unwrap();
        let before = system::total_working_set();
        let now = Instant::now();
        let mut c = Catalog::new(
            drives(),
            vec![format!(
                "{}/",
                base.to_string_lossy().replace('\\', "/").to_lowercase()
            )],
        );
        let mut vs = Volumes::start(&mut c);
        vs.restore(&mut c, &base);
        c.trim_views(&mut vs);
        eprintln!("before home={}", system::total_working_set());
        c.set_home(default_roots());
        while c.scanning() {
            vs.scan_step(&mut c);
        }
        assert!(!vs.restored().is_empty());
        c.trim_views(&mut vs);
        eprintln!(
            "before={before} loaded={} roots={} entries={} elapsed={:?}",
            system::total_working_set(),
            vs.restored().len(),
            c.counts().values().sum::<usize>(),
            now.elapsed()
        );
        for q in ["kiri", "ext:rs", "文件", "ab", "*"] {
            let (stop, wait) = std::sync::mpsc::channel::<()>();
            let sample = std::thread::spawn(move || {
                let mut peak = system::working_set_bytes();
                while wait
                    .recv_timeout(Duration::from_millis(1))
                    .is_err_and(|e| e == std::sync::mpsc::RecvTimeoutError::Timeout)
                {
                    peak = peak.max(system::working_set_bytes());
                }
                peak as f64 / 1048576.
            });
            let at = Instant::now();
            let _ = std::hint::black_box(c.find(q, Filter::All, &Default::default(), 0));
            let elapsed = at.elapsed();
            let scanned = system::total_working_set();
            stop.send(()).unwrap();
            let peak = sample.join().unwrap();
            c.trim_views(&mut vs);
            eprintln!(
                "{q}: {elapsed:?} peak_sample={peak:.1} MiB scanned={scanned} retained={}",
                system::total_working_set()
            );
        }
        let (rows, full, names) = c.snapshot_path_bytes();
        eprintln!("snapshot directories={rows} full paths={full} bytes stored names={names} bytes");
        drop((vs, c));
        eprintln!("unloaded={}", system::total_working_set());
    }
    #[test]
    fn result_can_be_opened_after_release() {
        let root = std::env::temp_dir().join(format!("possu-result-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("retained.txt");
        std::fs::write(&file, b"retained").unwrap();
        let mut c = Catalog::new(vec![(root.clone(), false)], vec![]);
        while c.scanning() {
            c.step();
        }
        let result = c.find("retained", Filter::All, &Default::default(), 0);
        drop(c);
        assert_eq!(result.entries.len(), 1);
        assert_eq!(std::fs::read(&result.entries[0].path).unwrap(), b"retained");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn fixed_roots_and_live_notifications() {
        let roots = drives();
        assert!(!roots.is_empty());
        assert!(
            roots
                .iter()
                .all(|(p, menu)| p.is_absolute() && p.parent().is_none() && !menu)
        );
        let root = std::env::temp_dir().join(format!("possu-events-{}", std::process::id()));
        let sub = root.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let mut c = Catalog::new(vec![(root.clone(), false)], vec![]);
        while c.scanning() {
            c.step();
        }
        let (send, recv) = mpsc::channel();
        use notify::Watcher;
        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = send.send(event);
        })
        .unwrap();
        watcher
            .watch(&root, notify::RecursiveMode::Recursive)
            .unwrap();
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
                    .unwrap()
                    .unwrap();
                if event.paths.contains(&file) {
                    assert!(c.changed(event.paths));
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
}
