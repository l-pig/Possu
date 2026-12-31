use possu_search::{Entry, Filter, Kind, PAGE_SIZE, SearchMode};
mod browse;
mod dialogs;
mod host;
#[cfg(feature = "screen-tools")]
pub use dialogs::{install_error, run_dialog};
mod motion;
mod recognition;
mod widgets;
use cpui::Color;
use host::*;
use possu_core::brand;
mod integration;
use std::{path::PathBuf, thread};
use widgets::*;
mod clipboard;
mod conflicts;
#[cfg(feature = "visual-test")]
mod fixtures;
mod icons;
mod index;
mod instance;
pub use instance::stop_for_update;
mod learning;
mod settings;
mod shell_icons;
#[cfg(feature = "windows-integration")]
mod standby;
mod system;
mod transform;
mod ui;

use possu_platform::shell::default_roots;
const TABS: [(&str, Filter); 5] = [
    ("全部", Filter::All),
    ("应用", Filter::Type(Kind::App)),
    ("文件", Filter::Type(Kind::File)),
    ("文件夹", Filter::Type(Kind::Folder)),
    ("置顶推荐", Filter::Pinned),
];
const PAGE: usize = 6;

struct Launcher {
    clips: clipboard::State,
    mounted: bool,
    #[cfg(feature = "windows-integration")]
    wake: standby::Wake,
    instance: Option<cpui_desktop::SingleInstance>,
    hide_epoch: u64,
    capture_handoff: Option<system::CaptureHandoff>,
    tray: Option<cpui_desktop::Tray>,
    login: bool,
    recording: Option<usize>,
    bindings: std::collections::HashMap<usize, cpui::Shortcut>,
    watcher: Option<possu_search::watch::Subscription>,
    watched: Vec<PathBuf>,
    ntfs: std::collections::HashSet<PathBuf>,
    restored: std::collections::HashSet<PathBuf>,
    journal_only: std::collections::HashSet<PathBuf>,
    watch_incomplete: bool,
    updated: String,
    counts: std::collections::HashMap<PathBuf, usize>,
    prefs: settings::Preferences,
    low_memory: bool,
    resources: settings::resources::Resources,
    roots: Vec<(PathBuf, bool)>,
    settings: Option<usize>,
    rule: TextEdit,
    worker: Option<std::sync::mpsc::Sender<index::Request>>,
    seq: u64,
    page: usize,
    searching: bool,
    search_mode: SearchMode,
    query_error: Option<&'static str>,
    #[cfg(feature = "visual-test")]
    fixture: possu_search::Catalog,
    scan_ms: Option<u128>,
    learning: learning::Panel,
    settings_error: &'static str,
    work_area: Option<(f32, f32)>,
    browser: Option<browse::Browser>,
    dir_job: Option<std::sync::Arc<()>>,
    preview: bool,
    preview_job: Option<std::sync::Arc<()>>,
    preview_size: Option<String>,
    folder_summary: possu_preview::FolderSummary,
    reading: bool,
    excerpt: String,
    notice: &'static str,
    copy_feedback: Option<(std::time::Instant, &'static str)>,
    pinned: std::collections::HashSet<PathBuf>,
    elapsed: u128,
    tab: usize,
    handle: AppHandle,
    keys: Option<integration::Keys>,
    transform: Option<transform::State>,
    recognition: recognition::State,
    smart: Vec<possu_plugins::smart::Suggestion>,
    query: TextEdit,
    entries: Vec<Entry>,
    shell_icons: shell_icons::Cache,
    hits: Vec<usize>,
    matches: [usize; 4],
    selected: usize,
    deferred: bool,
    index_asleep: bool,
    loading: bool,
    failed: bool,
    shortcut_error: bool,
    binding_errors: std::collections::HashMap<usize, &'static str>,
}

impl Launcher {
    fn group(&self, i: usize) -> usize {
        let e = &self.entries[i];
        if self.tab == 4 || (self.tab == 0 && self.pinned.contains(&e.path)) {
            0
        } else {
            e.kind.group()
        }
    }

    fn select_tab(&mut self, tab: usize, tx: &mut Tx) {
        self.tab = tab;
        tx.scroll_into_view("first");
        let was_preview = self.preview;
        self.preview = false;
        self.search();
        if was_preview != self.preview {
            self.sync_size(tx);
        }
        tx.focus("search", false);
    }

    fn clear(&mut self, tx: &mut Tx) {
        self.query.clear();
        self.select_tab(self.tab, tx);
    }

    fn toggle_preview(&mut self, tx: &mut Tx) {
        if let Some(b) = &mut self.browser {
            b.expanded = !b.expanded;
            self.update_preview();
            tx.focus("search", false);
            return;
        }
        self.preview = !self.preview && self.selected_hit().is_some();
        self.sync_size(tx);
        tx.scroll_into_view(format!("result-{}", self.selected));
        self.update_preview();
        tx.focus("search", false);
    }

    fn update_preview(&mut self) {
        self.notice = "";
        self.copy_feedback = None;
        self.failed = false;
        self.dir_job = None;
        self.preview_job = None;
        self.preview_size = None;
        self.folder_summary = Default::default();
        if self.selected_hit().is_none() && self.browser.is_none() {
            self.preview = false;
        }
        self.excerpt.clear();
        if self.preview
            && self.selected_hit().is_some()
            && self.browser.as_ref().is_none_or(|b| b.expanded)
        {
            self.preview_job = Some(std::sync::Arc::new(()));
            self.start_preview();
        }
    }

    fn close_preview(&mut self) {
        self.restore_search();
        self.preview = false;
        self.preview_job = None;
    }

    // Keep at most one reader. Dropping the old token cancels directory walks
    // immediately, and coalesces navigation to the most recent selection.
    fn start_preview(&mut self) {
        if self.reading || !self.preview {
            return;
        }
        let (Some(&i), Some(token)) = (self.selected_hit(), self.preview_job.as_ref()) else {
            return;
        };
        let job = std::sync::Arc::downgrade(token);
        let entry = &self.entries[i];
        let path = entry.path.clone();
        let document = entry.kind == Kind::File && !entry.is_shortcut();
        self.reading = true;
        let handle = self.handle.clone();
        thread::spawn(move || {
            let cancelled = || job.strong_count() == 0;
            let mut summary = possu_preview::FolderSummary::default();
            let size = possu_preview::measure_with_summary(&path, cancelled, &mut summary)
                .unwrap_or_else(|| "—".into());
            let excerpt = if document && !cancelled() {
                possu_preview::preview(&path)
            } else {
                String::new()
            };
            handle.update(move |s, _| {
                s.reading = false;
                if job.strong_count() != 0 {
                    s.preview_size = Some(size);
                    s.folder_summary = summary;
                    s.excerpt = excerpt;
                    s.preview_job = None;
                } else {
                    s.start_preview();
                }
            });
        });
    }

    fn perform(&mut self, action: usize, tx: &mut Tx) {
        let Some(&i) = self.selected_hit() else {
            return;
        };
        let path = self.entries[i].path.clone();
        let parent = path.parent().unwrap_or(&path);
        tx.focus("search", false);
        match action {
            1 => self.open(tx),
            2 => self.launch(parent),
            3 => tx.copy_then(
                possu_platform::clipboard::Content::Text(path.display().to_string()),
                |s: &mut Launcher, result, _| {
                    let message = if result.is_ok() {
                        "已复制路径"
                    } else {
                        "复制失败"
                    };
                    s.copy_feedback = Some((
                        std::time::Instant::now() + std::time::Duration::from_millis(1600),
                        message,
                    ));
                },
            ),
            4 => {
                let dir = if self.entries[i].kind == Kind::Folder && !self.entries[i].is_shortcut()
                {
                    path.as_path()
                } else {
                    parent
                };
                self.notice = match possu_platform::shell::open_terminal(dir) {
                    Ok(()) => "已启动终端",
                    Err(possu_platform::shell::TerminalError::Unavailable) => "无法定位终端",
                    Err(possu_platform::shell::TerminalError::Launch) => "无法启动终端",
                };
            }
            5 => {
                if !self.pinned.remove(&path) {
                    self.pinned.insert(path);
                }
                if self.browser.is_none() {
                    self.search();
                }
            }
            _ => {}
        }
    }
    fn commands(&self) -> &'static [crate::commands::Command] {
        if self.browser.is_none() && self.tab == 0 && self.page == 0 {
            let results = crate::commands::matching(&self.query.text);
            if crate::visual()
                || results
                    .first()
                    .is_some_and(|&cmd| possu_platform::screens::resolve(cmd).is_some())
            {
                results
            } else if results.contains(&crate::commands::Command::Clipboard) {
                &[crate::commands::Command::Clipboard]
            } else {
                &[]
            }
        } else {
            &[]
        }
    }
    fn command_count(&self) -> usize {
        self.commands().len() + self.smart.len()
    }
    fn selected_hit(&self) -> Option<&usize> {
        if self
            .browser
            .as_ref()
            .is_some_and(|b| b.listing.children.is_empty())
        {
            return Some(&0);
        }
        self.hits
            .get(self.selected.checked_sub(self.command_count())?)
    }
    fn smart_action(&mut self, tx: &mut Tx, close: bool) {
        let Some(item) = self.smart.get(self.selected) else {
            return;
        };
        if close && item.tool == "url" {
            if !crate::visual() {
                let url = match item.value.parse::<std::net::IpAddr>() {
                    Ok(std::net::IpAddr::V4(ip)) => format!("http://{ip}"),
                    Ok(std::net::IpAddr::V6(ip)) => format!("http://[{ip}]"),
                    Err(_) => item.value.clone(),
                };
                self.launch(std::path::Path::new(&url));
            }
            return;
        }
        let ok = tx.copy(&item.value).is_ok();
        if ok && close {
            self.dismiss(tx);
        } else {
            self.copy_feedback = Some((
                std::time::Instant::now() + std::time::Duration::from_millis(1600),
                if ok {
                    "已复制结果"
                } else {
                    "复制失败"
                },
            ));
        }
    }
    fn smart_preview(&mut self, tx: &mut Tx) {
        let Some(item) = self.smart.get_mut(self.selected) else {
            return;
        };
        if item.alternate.is_some() || item.tab.is_some() {
            item.toggle();
            self.copy_feedback = None;
        } else if item.swatch.is_some() {
            self.selected = (self.selected + 1) % self.smart.len();
            self.update_preview();
        } else {
            let tool = item.tool;
            self.open_transform(tool, tx);
        }
    }
    fn open(&mut self, tx: &mut Tx) {
        if self.selected < self.smart.len() {
            self.smart_action(tx, true);
            return;
        }
        if let Some(&cmd) = self.commands().get(self.selected) {
            match cmd {
                crate::commands::Command::Clipboard => self.open_clips(tx),
                tool => self.start_capture(tool),
            }
            return;
        }
        let Some(&i) = self.selected_hit() else {
            return;
        };
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            tx.opened.push(self.entries[i].path.clone());
            return;
        }
        let path = self.entries[i].path.clone();
        self.failed = !system::shell_open(&path);
        if self.failed {
            return;
        }
        // Only a successful result activation can teach the ranker. Other shell
        // actions (URLs, shortcuts, reveal in folder) use launch() separately.
        if self.browser.is_none()
            && self.prefs.learning == learning::Mode::Active
            && self.search_mode == SearchMode::Text
            && self.query.text.len() <= 256
            && self.smart.is_empty()
            && self.commands().is_empty()
            && (self.tab == 0 && self.page == 0
                || possu_plugins::smart::recognize(&self.query.text).is_empty())
            && let Some(worker) = &self.worker
        {
            let _ = worker.send(index::Request::Learn(learning::Action::Open(
                self.query.text.clone(),
                path,
            )));
        }
        if self.can_hide() {
            self.hide();
        }
    }

    fn launch(&mut self, target: &std::path::Path) {
        self.failed = !system::shell_open(target);

        if !self.failed && self.can_hide() {
            self.hide()
        }
    }

    fn dismiss(&mut self, _: &mut Tx) {
        self.clear_clips();

        if !self.can_hide() {
            self.handle.quit()
        } else {
            self.hide()
        }
    }

    fn previous_page(&mut self, tx: &mut Tx) {
        if self.selected == 0 && self.page > 0 {
            self.request_page(self.page - 1);
            return;
        }
        self.selected = self.selected.saturating_sub(PAGE);
        self.update_preview();
        tx.focus("search", false);
    }

    fn next_page(&mut self, tx: &mut Tx) {
        if self.selected + 1 == (self.hits.len() + self.command_count())
            && self.matches.iter().filter(|&&n| n > 0).count() == 1
            && self.matches.iter().sum::<usize>() > (self.page + 1) * PAGE_SIZE
        {
            self.request_page(self.page + 1);
            return;
        }
        self.selected =
            (self.selected + PAGE).min((self.hits.len() + self.command_count()).saturating_sub(1));
        self.update_preview();
        tx.focus("search", false);
    }

    fn key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.clips.bin_open() {
            self.bin_key(event, tx);
            return true;
        }
        if self.settings.is_some() {
            return false;
        }
        if self.transform.is_some() {
            return self.transform_key(event, tx);
        }
        let chord = system::chord(event);
        if chord.as_deref() == Some("Ctrl+,") {
            self.show_settings(tx);
            return true;
        }
        if event.key == Key::Enter && tx.key_repeat() {
            return true;
        }
        if event.key == Key::Enter
            && !event.mods.ctrl
            && !event.mods.alt
            && !event.logo
            && !event.mods.shift
        {
            if self.clips.active {
                self.clip_action(tx, false);
            } else {
                self.open(tx);
            }
            return true;
        }
        if self.clips.active {
            return self.clip_key(event, tx);
        }
        if self.browse_key(event, tx) {
            return true;
        }
        let n = self.hits.len() + self.command_count();
        if let Some(key) = chord {
            if key == "Ctrl+V" && self.browser.is_none() {
                self.paste_qr();
                return false;
            }
            if let Some(index) = ["Ctrl+0", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4"]
                .iter()
                .position(|k| *k == key)
            {
                self.restore_search();
                self.select_tab(index, tx);
                return true;
            }
            if self.selected < self.smart.len() {
                if key == "Ctrl+C" && !tx.query_selected {
                    self.smart_action(tx, false);
                    return true;
                }
                if key == self.prefs.keys[2] {
                    self.smart_preview(tx);
                    return true;
                }
            }
            if self.prefs.keys[2] == key {
                self.toggle_preview(tx);
                return true;
            }
            // Let CPUI copy the selected query text before invoking a result action.
            if key == "Ctrl+C" && tx.query_selected {
                return false;
            }
            for i in 0..4 {
                if !self.prefs.disabled_keys[i]
                    && self.prefs.keys[i + 3] == key
                    && (i != 1 || self.selected_hit().is_some())
                {
                    self.perform(i + 2, tx);
                    return true;
                }
            }
        }
        let was_preview = self.preview;
        match &event.key {
            Key::Down if n > 0 => self.selected = (self.selected + 1) % n,
            Key::Up if n > 0 => self.selected = (self.selected + n - 1) % n,
            Key::PageDown => self.next_page(tx),
            Key::PageUp => self.previous_page(tx),
            Key::Text(k)
                if self.preview
                    && self
                        .browser
                        .as_ref()
                        .is_none_or(|b| b.expanded && !tx.editing_query)
                    && k.len() == 1
                    && ("1"..="5").contains(&k.as_str()) =>
            {
                self.perform((k.as_bytes()[0] - b'0') as usize, tx)
            }
            Key::Escape if self.query_error.is_some() => self.clear(tx),
            Key::Escape if self.preview => self.toggle_preview(tx),
            Key::Escape if self.tab != 0 => self.select_tab(0, tx),
            Key::Escape => self.dismiss(tx),
            Key::Function(2) if cfg!(feature = "windows-integration") => {
                self.start_capture(system::CaptureMode::Sampler)
            }
            Key::Function(4)
                if cfg!(feature = "windows-integration")
                    && !event.mods.alt
                    && !event.mods.ctrl
                    && !event.mods.shift
                    && !event.logo =>
            {
                self.start_capture(system::CaptureMode::Ruler)
            }
            Key::Function(5) => self.refresh(),
            _ => return false,
        }
        if matches!(event.key, Key::Up | Key::Down) {
            self.update_preview();
        }
        if was_preview != self.preview {
            self.sync_size(tx);
        }
        tx.scroll_into_view(format!("result-{}", self.selected));
        true
    }
}

pub fn run() {
    let prefs = settings::Preferences::load();
    let low_memory = prefs.low_memory;
    let settings_error = if prefs.load_failed {
        "无法读取设置，当前更改仅本次有效"
    } else {
        ""
    };
    let (handle, events) = host::channel();
    #[cfg(feature = "windows-integration")]
    let incoming = !crate::visual() && standby::incoming();
    #[cfg(feature = "windows-integration")]
    let (session, takeover) = if incoming {
        let Ok((guard, session)) = standby::receive() else {
            return;
        };
        (session, Some(guard))
    } else {
        (standby::Session::default(), None)
    };
    let instance = if crate::visual() {
        None
    } else {
        #[cfg(feature = "windows-integration")]
        let result = if takeover.is_some() {
            cpui_desktop::SingleInstance::acquire_with(instance::ID, ["--background"])
        } else {
            instance::start()
        };
        #[cfg(not(feature = "windows-integration"))]
        let result = instance::start();
        match result {
            Ok(cpui_desktop::Acquired::Held(instance)) => Some(instance),
            Ok(cpui_desktop::Acquired::Forwarded) => return,
            Err(e) => {
                eprintln!("Possu instance: {e}");
                None
            }
        }
    };
    #[cfg(feature = "windows-integration")]
    drop(takeover);
    if !crate::visual() {
        possu_platform::clipboard::set_recording(prefs.auto_clipboard);
    }
    #[cfg(feature = "windows-integration")]
    let wake = {
        let background = std::env::args_os().any(|a| a == "--background");
        if (incoming || background && low_memory && prefs.standby)
            && let Some(endpoint) = &instance
        {
            let wake = standby::wait(endpoint, &prefs, &handle);
            if matches!(wake, standby::Wake::Quit) {
                return;
            }
            wake
        } else {
            standby::Wake::Search
        }
    };
    #[cfg(not(feature = "windows-integration"))]
    let (query, pins, tab) = (TextEdit::new(""), Default::default(), 0);
    #[cfg(feature = "screen-tools")]
    if let Err(path) = possu_core::resources::initialize() {
        install_error(format!("安装文件缺失或损坏，请重新安装 Possu。\n{path}"));
        return;
    }
    #[cfg(feature = "windows-integration")]
    let (query, pins, tab) = (TextEdit::new(&session.query), session.pins, session.tab);
    let mut query = query;
    query.focused = true;
    let mut s = Launcher {
        clips: Default::default(),
        mounted: false,
        #[cfg(feature = "windows-integration")]
        wake,
        hide_epoch: 0,
        capture_handoff: None,
        tray: None,
        login: false,
        recording: None,
        bindings: Default::default(),
        watcher: None,
        watched: Vec::new(),
        ntfs: Default::default(),
        restored: Default::default(),
        journal_only: Default::default(),
        watch_incomplete: false,
        updated: String::new(),
        counts: Default::default(),
        prefs,
        low_memory,
        resources: Default::default(),
        roots: Vec::new(),
        settings: None,
        rule: TextEdit::new(""),
        worker: None,
        seq: 0,
        page: 0,
        searching: false,
        search_mode: SearchMode::Text,
        query_error: None,
        #[cfg(feature = "visual-test")]
        fixture: Default::default(),
        scan_ms: None,
        learning: Default::default(),
        settings_error,
        work_area: None,
        browser: None,
        dir_job: None,
        preview: false,
        preview_job: None,
        preview_size: None,
        folder_summary: Default::default(),
        reading: false,
        excerpt: String::new(),
        notice: "",
        copy_feedback: None,
        pinned: pins,
        instance,
        elapsed: 0,
        tab,
        handle,
        keys: None,
        transform: None,
        recognition: Default::default(),
        smart: vec![],
        query,
        entries: vec![],
        shell_icons: Default::default(),
        hits: vec![],
        matches: [0; 4],
        selected: 0,
        deferred: false,
        index_asleep: false,
        loading: false,
        failed: false,
        shortcut_error: false,
        binding_errors: Default::default(),
    };
    #[cfg(feature = "visual-test")]
    if crate::visual() {
        fixtures::populate(&mut s);
    }
    if !crate::visual() {
        #[cfg(feature = "windows-integration")]
        {
            s.clips.pinned = session.clips;
        }
        s.refresh();
    }
    host::run(s, events);
}
