//! Shared file browser for settings and standalone screen tools.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};
#[cfg(feature = "visual-test")]
pub(super) mod fixture;
mod view;

// Scope the picker fonts to these stacks. The launcher keeps its font family.
const BODY: cpui::FontKind = cpui::FontKind::Custom(0);
const LABEL: cpui::FontKind = cpui::FontKind::Custom(1);
pub(super) fn register_fonts(fonts: &mut cpui::FontSet) {
    use cpui::{FontSpec::Bytes, FontStack};
    let text = FontStack::proportional(vec![
        Bytes(possu_core::asset!("assets/fonts/Inter-Regular.ttf")),
        Bytes(possu_core::asset!("assets/fonts/Inter-SemiBold.ttf")),
        cpui::FontSpec::Name("Microsoft YaHei UI".into()),
        cpui::FontSpec::Name("Segoe UI".into()),
    ]);
    let body = fonts.add(text);
    let mono = vec![
        cpui::FontSpec::Name("Consolas".into()),
        Bytes(possu_core::asset!("assets/fonts/JetBrainsMono-Medium.ttf")),
        cpui::FontSpec::Name("Microsoft YaHei UI".into()),
    ];
    fonts.mono = mono.clone();
    let label = fonts.add(FontStack::proportional(mono));
    debug_assert_eq!((body, label), (BODY, LABEL));
}
pub(super) const SIZE: (f32, f32) = (880., 580.);

pub(super) fn size_for(area: Option<(f32, f32)>) -> (f32, f32) {
    area.map_or(SIZE, |(w, h)| {
        ((w - 32.).clamp(720., SIZE.0), (h - 32.).clamp(480., SIZE.1))
    })
}
#[cfg(feature = "screen-tools")]
pub use view::{install_error, run_dialog};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Open,
    Folder,
    #[cfg_attr(not(feature = "screen-tools"), allow(dead_code))]
    Save(&'static str),
}

struct Entry {
    path: PathBuf,
    name: String,
    dir: bool,
    modified: String,
    size: String,
}

fn list(dir: &Path, mode: Mode) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for file in fs::read_dir(dir)? {
        let Ok(file) = file else { continue };
        let path = file.path();
        let meta = fs::metadata(&path);
        let dir = meta.as_ref().is_ok_and(fs::Metadata::is_dir);
        if !dir
            && (mode == Mode::Folder
                || matches!(mode,Mode::Save(ext) if !path.extension().is_some_and(|v|v.eq_ignore_ascii_case(ext))))
        {
            continue;
        }
        let modified = meta
            .as_ref()
            .map(|m| possu_core::time::file_date(possu_platform::metadata::modified(m)))
            .unwrap_or_default();
        let size = match meta {
            Ok(m) if !dir && m.len() >= 1048576 => format!("{:.1} MB", m.len() as f64 / 1048576.),
            Ok(m) if !dir => format!("{} KB", m.len().div_ceil(1024)),
            _ => "—".into(),
        };
        entries.push(Entry {
            path,
            name: file.file_name().to_string_lossy().into_owned(),
            dir,
            modified,
            size,
        });
    }
    entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(entries)
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Address,
    Name,
}

use possu_platform::shell::Place;
type Selection = (PathBuf, bool);
pub(super) struct Picker {
    mode: Mode,
    dark: Option<bool>,
    dir: PathBuf,
    address: String,
    name: String,
    filter: String,
    extension: &'static str,
    places: Vec<Place>,
    disks: Option<mpsc::Receiver<Vec<Place>>>,
    pending: Option<mpsc::Receiver<io::Result<Vec<Entry>>>>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    reveal: bool,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    focus: Option<Focus>,
    error: String,
    overwrite: Option<PathBuf>,
    replace: bool,
    result: Option<Option<Selection>>,
}

impl Picker {
    pub(super) fn new(mode: Mode) -> Self {
        let places = possu_platform::shell::locations();
        let preferred = match mode {
            Mode::Save("png") => "图片",
            Mode::Save(_) => "视频",
            _ => "桌面",
        };
        let dir = places
            .iter()
            .find(|(n, p, _)| *n == preferred && p.is_dir())
            .or(places.first())
            .map(|v| v.1.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(possu_platform::shell::volumes());
        });
        let name = match mode {
            Mode::Save("png") => possu_core::time::recording_name(false)
                .replace("Possu_Record_", "Possu_")
                .replace(".mp4", ".png"),
            Mode::Save(_) => possu_core::time::recording_name(false),
            _ => String::new(),
        };
        let mut state = Self {
            mode,
            dir: dir.clone(),
            address: String::new(),
            name,
            filter: String::new(),
            extension: "",
            places,
            disks: Some(rx),
            pending: None,
            entries: vec![],
            visible: vec![],
            selected: None,
            reveal: false,
            back: vec![],
            forward: vec![],
            focus: None,
            error: String::new(),
            overwrite: None,
            replace: false,
            result: None,
            dark: None,
        };
        state.load(dir);
        state
    }
    pub(super) fn take_result(&mut self) -> Option<Option<Selection>> {
        self.result.take()
    }
    pub(super) fn load(&mut self, path: PathBuf) {
        self.dir = path.clone();
        self.address = path.to_string_lossy().into_owned();
        match self.mode {
            Mode::Folder => self.name = self.address.clone(),
            Mode::Open => self.name.clear(),
            _ => {}
        }
        self.error.clear();
        self.filter.clear();
        self.selected = None;
        self.reveal = true;
        self.entries.clear();
        self.visible.clear();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let mode = self.mode;
        thread::spawn(move || {
            let _ = tx.send(list(&path, mode));
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.disks {
            match rx.try_recv() {
                Ok(disks) => {
                    self.places.extend(disks);
                    self.places.sort_by_key(|(label, path, _)| match *label {
                        "主目录" | "视频" => (2, String::new()),
                        "磁盘" | "根目录" => (1, path.to_string_lossy().to_lowercase()),
                        _ => (0, String::new()),
                    });
                    self.disks = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.disks = None,
                _ => {}
            }
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err(io::Error::other("读取目录失败")),
                Ok(items) => items,
            };
            self.pending = None;
            match result {
                Ok(items) => {
                    self.entries = items;
                    self.refilter();
                }
                Err(e) => self.error = format!("无法读取目录 · {e}"),
            }
        }
    }
    fn refilter(&mut self) {
        let needle = self.filter.to_lowercase();
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                ((e.dir
                    || self.extension.is_empty()
                    || e.path.extension().is_some_and(|ext| {
                        self.extension
                            .split(';')
                            .any(|kind| ext.eq_ignore_ascii_case(kind))
                    }))
                    && (needle.is_empty() || e.name.to_lowercase().contains(&needle)))
                .then_some(i)
            })
            .collect();
        self.reveal = true;
        // A background listing may finish after the user has started typing.
        if self.selected.take().is_none() {
            return;
        }
        if self.mode == Mode::Open {
            self.name.clear()
        }
        if self.mode == Mode::Folder {
            self.name = self.address_for_dir()
        }
    }
    fn address_for_dir(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }
    fn navigate(&mut self, path: PathBuf) {
        if path != self.dir {
            self.back.push(self.dir.clone());
            self.forward.clear();
        }
        self.load(path)
    }
    fn history(&mut self, back: bool) {
        let (from, to) = if back {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        if let Some(path) = from.pop() {
            to.push(self.dir.clone());
            self.load(path);
        }
    }
    fn up(&mut self) {
        if let Some(parent) = self.dir.parent() {
            self.navigate(parent.to_owned())
        }
    }
    fn select(&mut self, index: usize) {
        let Some(&id) = self.visible.get(index) else {
            return;
        };
        let e = &self.entries[id];
        self.selected = Some(index);
        self.error.clear();
        if self.mode == Mode::Folder {
            self.name = e.path.to_string_lossy().into_owned()
        } else if !e.dir {
            self.name = e.name.clone()
        } else if self.mode == Mode::Open {
            self.name.clear()
        }
    }
    fn step(&mut self, up: bool) {
        if self.visible.is_empty() {
            return;
        }
        let i = self.selected.map_or(0, |i| {
            if up {
                i.saturating_sub(1)
            } else {
                (i + 1).min(self.visible.len() - 1)
            }
        });
        self.select(i);
        self.reveal = true;
    }
    fn submit(&mut self, address: bool, enter_dir: bool) {
        let target = if address {
            self.dir.join(self.address.trim().trim_matches('"'))
        } else if let Some(i) = self.selected {
            self.entries[self.visible[i]].path.clone()
        } else {
            if self.name.trim().is_empty() {
                self.error = "请输入文件名或选择项目".into();
                return;
            }
            self.dir.join(self.name.trim().trim_matches('"'))
        };
        if target.is_dir() {
            if self.mode == Mode::Folder && !address && !enter_dir {
                self.result = Some(Some((target, false)));
            } else {
                self.navigate(target)
            }
            return;
        }
        if !target.is_absolute() {
            self.error = "请输入有效的完整路径".into();
            return;
        }
        match self.mode {
            Mode::Open if target.is_file() => self.result = Some(Some((target, false))),
            Mode::Open => self.error = "找不到该文件，请检查路径".into(),
            Mode::Folder => self.error = "请选择有效的文件夹".into(),
            Mode::Save(ext) => {
                let mut target = target;
                if target.file_name().is_none() || !target.parent().is_some_and(Path::is_dir) {
                    self.error = "目标目录不存在".into();
                    return;
                }
                if target.extension().is_none() {
                    target.set_extension(ext);
                }
                if !target
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case(ext))
                {
                    self.error = format!("请使用 .{ext} 扩展名");
                    return;
                }
                match target.symlink_metadata() {
                    Ok(m) if m.is_file() => {
                        self.overwrite = Some(target);
                        self.replace = false;
                    }
                    Ok(_) => self.error = "该位置不是常规文件，请更换文件名".into(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        self.result = Some(Some((target, false)))
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
        }
    }
    fn decide(&mut self, replace: bool) {
        if let Some(path) = self.overwrite.take() {
            if replace {
                self.result = Some(Some((path, true)))
            } else {
                self.focus = Some(Focus::Name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn picker_tracks_logical_work_area() {
        assert_eq!(size_for(None), SIZE);
        assert_eq!(size_for(Some((1280., 800.))), (880., 580.));
        assert_eq!(size_for(Some((820., 560.))), (788., 528.));
        assert_eq!(size_for(Some((750., 500.))), (720., 480.));
    }

    use super::*;
    #[test]
    fn browse_filter_and_select() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("子目录")).unwrap();
        fs::write(dir.join("图.PNG"), []).unwrap();
        fs::write(dir.join("文本.txt"), []).unwrap();
        fs::write(dir.join("报告.docx"), []).unwrap();
        fs::write(dir.join("配置.JSON"), []).unwrap();
        let mut p = Picker::new(Mode::Open);
        p.load(dir.to_owned());
        p.pending = None;
        p.entries = list(dir, p.mode).unwrap();
        p.extension = "docx;json";
        p.refilter();
        assert_eq!(p.visible.len(), 3);
        p.extension = "png";
        p.refilter();
        assert_eq!(p.visible.len(), 2);
        p.select(0);
        p.submit(false, true);
        assert_eq!(p.dir, dir.join("子目录"));
        p.history(true);
        assert_eq!(p.dir, dir);
        p.history(false);
        p.up();
        assert_eq!(p.dir, dir);
        p.entries = list(dir, p.mode).unwrap();
        p.filter = "图".into();
        p.refilter();
        p.step(false);
        p.submit(false, true);
        assert_eq!(p.take_result(), Some(Some((dir.join("图.PNG"), false))));
        p.mode = Mode::Folder;
        p.entries = list(dir, p.mode).unwrap();
        assert_eq!(p.entries.len(), 1);
        p.filter.clear();
        p.refilter();
        p.select(0);
        p.submit(false, false);
        assert_eq!(p.take_result(), Some(Some((dir.join("子目录"), false))));
    }
    #[test]
    fn save_and_confirm() {
        let root = tempfile::tempdir().unwrap();
        for ext in ["png", "mp4"] {
            let mut p = Picker::new(Mode::Save(ext));
            p.load(root.path().to_owned());
            p.name = "测试.txt".into();
            p.submit(false, false);
            assert!(p.take_result().is_none());
            p.name = "测试".into();
            let path = root.path().join("测试").with_extension(ext);
            p.submit(false, false);
            assert_eq!(p.take_result(), Some(Some((path.clone(), false))));
            fs::write(&path, b"old").unwrap();
            p.submit(false, false);
            assert_eq!(p.overwrite.as_ref(), Some(&path));
            assert!(!p.replace);
            p.decide(p.replace);
            assert!(p.take_result().is_none());
            assert!(p.focus == Some(Focus::Name));
            p.submit(false, false);
            p.decide(true);
            assert_eq!(p.take_result(), Some(Some((path.clone(), true))));
            assert_eq!(fs::read(path).unwrap(), b"old");
        }
    }
}
