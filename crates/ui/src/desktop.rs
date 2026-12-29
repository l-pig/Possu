use possu_search::{Entry, Filter, Kind, PAGE_SIZE, SearchMode};
mod host;
mod motion;
mod widgets;
use cpui::Color;
use host::*;
use possu_core::brand;
mod integration;
use std::{path::PathBuf, thread};
use widgets::*;
mod clipboard;
#[cfg(feature = "visual-test")]
mod fixtures;
mod icons;
mod index;
mod instance;
use possu_files::links;
mod settings;
mod shell_icons;
mod standby;
mod system;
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
    wake: standby::Wake,
    hide_epoch: u64,
    tray: Option<cpui_desktop::Tray>,
    login: bool,
    recording: Option<usize>,
    bindings: std::collections::HashMap<usize, cpui::Shortcut>,
    watcher: Option<notify::RecommendedWatcher>,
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
    settings_error: &'static str,
    preview: bool,
    generation: u64,
    reading: bool,
    excerpt: String,
    notice: &'static str,
    pinned: std::collections::HashSet<PathBuf>,
    elapsed: u128,
    tab: usize,
    handle: AppHandle,
    keys: Option<integration::Keys>,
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
        self.preview = !self.preview && self.selected_hit().is_some();
        self.sync_size(tx);
        tx.scroll_into_view(format!("result-{}", self.selected));
        self.update_preview();
        tx.focus("search", false);
    }

    fn update_preview(&mut self) {
        self.notice = "";
        self.failed = false;
        self.generation += 1;
        if self.selected_hit().is_none() {
            self.preview = false;
        }
        self.excerpt.clear();
        if !self.preview || self.reading {
            return;
        }
        let Some(&i) = self.selected_hit() else {
            return;
        };
        let entry = &self.entries[i];
        if entry.kind != Kind::File {
            return;
        }
        let path = entry.path.clone();
        self.reading = true;
        let generation = self.generation;
        let handle = self.handle.clone();
        thread::spawn(move || {
            let excerpt = possu_preview::preview(&path);
            handle.update(move |s, _| {
                s.reading = false;
                if s.generation == generation {
                    s.excerpt = excerpt;
                } else {
                    // Coalesce navigation while the previous file was being read.
                    s.update_preview();
                }
            });
        });
    }

    fn perform(&mut self, action: usize, tx: &mut Tx) {
        let Some(&i) = self.selected_hit() else {
            return;
        };
        let path = self.entries[i].path.clone();
        let Some(parent) = path.parent() else { return };
        tx.focus("search", false);
        match action {
            1 => self.open(tx),
            2 => self.launch(parent),
            3 => tx.copy_then(path.display().to_string(), |s: &mut Launcher, result, _| {
                s.notice = if result.is_ok() {
                    "已复制路径"
                } else {
                    "复制失败"
                };
            }),
            4 => {
                let dir = if self.entries[i].kind == Kind::Folder {
                    path.as_path()
                } else {
                    parent
                };
                let Some(local) = std::env::var_os("LOCALAPPDATA") else {
                    self.notice = "无法定位 Windows Terminal";
                    return;
                };
                let terminal = PathBuf::from(local).join("Microsoft/WindowsApps/wt.exe");
                self.notice = if std::process::Command::new(terminal)
                    .current_dir(dir)
                    .args(["-d", "."])
                    .spawn()
                    .is_ok()
                {
                    "已启动终端"
                } else {
                    "无法启动 Windows Terminal"
                };
            }
            5 => {
                if !self.pinned.remove(&path) {
                    self.pinned.insert(path);
                }
                self.search();
            }
            _ => {}
        }
    }
    fn commands(&self) -> &'static [crate::commands::Command] {
        if self.tab == 0 && self.page == 0 {
            crate::commands::matching(&self.query.text)
        } else {
            &[]
        }
    }
    fn command_count(&self) -> usize {
        self.commands().len()
    }
    fn selected_hit(&self) -> Option<&usize> {
        self.hits
            .get(self.selected.checked_sub(self.command_count())?)
    }
    fn open(&mut self, tx: &mut Tx) {
        use crate::commands::Command;
        if let Some(cmd) = self.commands().get(self.selected) {
            match cmd {
                Command::Screenshot => self.screenshot(),
                Command::Recordings => self.start_capture(system::CaptureMode::Recordings),
                Command::Clipboard => self.open_clips(tx),
                Command::Ruler => self.start_capture(system::CaptureMode::Ruler),
                Command::Sampler => self.start_capture(system::CaptureMode::Sampler),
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
        self.launch(&self.entries[i].path.clone());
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
        if self.settings.is_some() {
            return false;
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
        let n = self.hits.len() + self.command_count();
        if let Some(key) = chord {
            if let Some(index) = ["Ctrl+0", "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4"]
                .iter()
                .position(|k| *k == key)
            {
                self.select_tab(index, tx);
                return true;
            }
            if self.prefs.keys[2] == key {
                self.toggle_preview(tx);
                return true;
            }
            for i in 0..4 {
                if !self.prefs.disabled_keys[i]
                    && self.prefs.keys[i + 3] == key
                    && (i != 1 || self.preview)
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
            Key::Text(k) if self.preview && k.len() == 1 && ("1"..="5").contains(&k.as_str()) => {
                self.perform((k.as_bytes()[0] - b'0') as usize, tx)
            }
            Key::Escape if self.query_error.is_some() => self.clear(tx),
            Key::Escape if self.preview => self.toggle_preview(tx),
            Key::Escape if self.tab != 0 => self.select_tab(0, tx),
            Key::Escape => self.dismiss(tx),
            Key::Function(2) => self.start_capture(system::CaptureMode::Sampler),
            Key::Function(4)
                if !event.mods.alt && !event.mods.ctrl && !event.mods.shift && !event.logo =>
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
    let mut session = standby::Session::default();
    let background = std::env::args_os().any(|a| a == "--background");
    let incoming = !crate::visual() && standby::incoming();
    let event = if crate::visual() {
        None
    } else if incoming {
        let Ok((event, transfer)) = standby::receive() else {
            return;
        };
        session = transfer;
        Some(event)
    } else {
        match instance::start() {
            Ok(instance::Instance::Existing) => return,
            Ok(instance::Instance::Primary(event)) => Some(event),
            Err(_) => None,
        }
    };

    let prefs = settings::Preferences::load();
    let low_memory = prefs.low_memory;
    let mut wake = standby::Wake::Search;
    if (incoming || background && low_memory && prefs.standby)
        && let Some(e) = &event
    {
        wake = standby::wait(e, &prefs);
        if matches!(wake, standby::Wake::Quit) {
            return;
        }
    }
    let (handle, events) = host::channel();
    if let Some(event) = event {
        instance::listen(event, handle.clone());
    }

    let mut query = TextEdit::new(&session.query);
    query.focused = true;
    let mut s = Launcher {
        clips: Default::default(),
        mounted: false,
        wake,
        hide_epoch: 0,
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
        settings_error: "",
        preview: false,
        generation: 0,
        reading: false,
        excerpt: String::new(),
        notice: "",
        pinned: session.pins,
        elapsed: 0,
        tab: session.tab,
        handle,
        keys: None,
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
        s.clips.pinned = session.clips;
        s.refresh();
    }
    host::run(s, events);
}
