use super::*;
use integration::Action;
use notify::Watcher;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) enum CaptureMode {
    Screenshot,
    Recordings,
    Sampler,
    Ruler,
}

pub fn chord(e: &KeyEvent) -> Option<String> {
    let mut out = String::new();
    if e.mods.ctrl || e.mods.cmd {
        out.push_str("Ctrl+")
    }
    if e.mods.alt {
        out.push_str("Alt+")
    }
    if e.mods.shift {
        out.push_str("Shift+")
    }
    if e.logo {
        out.push_str("Win+")
    }
    match &e.key {
        Key::Enter => out.push_str("Enter"),
        Key::Tab => out.push_str("Tab"),
        Key::Text(v) if v == " " => out.push_str("Space"),
        Key::Text(v) if v.len() == 1 => out.push_str(&v.to_ascii_uppercase()),
        Key::Function(i) => out.push_str(&format!("F{i}")),
        _ => return None,
    }
    Some(out)
}
#[cfg(test)]
pub fn working_set_bytes() -> usize {
    possu_platform::process::memory().map_or(0, |m| m.total_ws as usize)
}
#[cfg(test)]
pub fn total_working_set() -> String {
    format!("{:.1} MiB", working_set_bytes() as f64 / 1048576.)
}
pub use possu_platform::time::clock;

impl Launcher {
    pub(super) fn page_size(&self) -> (f32, f32) {
        if self.settings.is_some() {
            (1024., 760.)
        } else if self.clips.active {
            (720., 476.)
        } else if self.preview {
            (880., 512.)
        } else {
            (680., 516.)
        }
    }
    pub(super) fn sync_size(&self, tx: &mut Tx) {
        tx.resize_window(self.page_size());
    }
    pub(super) fn screenshot(&mut self) {
        self.start_capture(CaptureMode::Screenshot);
    }
    pub(super) fn start_capture(&mut self, mode: CaptureMode) {
        if crate::visual() && std::env::var_os("POSSU_LIVE_FIXTURE").is_none() {
            return;
        }
        // Freeze the desktop as it is, including an already visible search window.
        if matches!(mode, CaptureMode::Screenshot) {
            if crate::visual() {
                self.notice = "fixture-capture";
            } else if !screen_clip(mode) {
                self.notice = "无法启动 Possu 截图";
                self.handle.show();
            }
            return;
        }
        self.clear_clips();
        self.hide();
        // CPUI commits the hide after this update. Reject stale requests on reactivation.
        let epoch = self.hide_epoch;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(90));
            handle.update(move |s, tx| {
                if s.hide_epoch != epoch {
                    return;
                }
                if crate::visual() {
                    assert!(!tx.window_visible());
                    s.notice = "fixture-hidden";
                    return;
                }
                if tx.window_visible() || !screen_clip(mode) {
                    s.show(tx);
                    s.notice = match mode {
                        CaptureMode::Recordings => "无法打开录屏历史",
                        CaptureMode::Screenshot => "无法启动 Possu 截图",
                        CaptureMode::Sampler => "无法启动 Possu 取色器",
                        CaptureMode::Ruler => "无法启动 Possu 测距工具",
                    };
                } else if !s.can_hide() {
                    s.handle.quit();
                }
            });
        });
    }
    pub(super) fn show(&mut self, tx: &mut Tx) {
        self.hide_epoch = self.hide_epoch.wrapping_add(1);
        self.clear_clips();
        self.settings = None;
        self.cancel_recording();
        self.preview = false;
        if !self.prefs.keep_query {
            self.tab = 0;
            self.query.clear();
        }
        self.query.focused = true;
        self.search();
        self.handle.show();

        self.sync_size(tx);
        tx.focus("search", false);
    }
    pub(super) fn mount(&mut self, tx: &mut Tx) {
        if self.mounted {
            return;
        }
        self.mounted = true;
        self.login = integration::login_enabled();
        self.retry_shortcuts();
        if self.binding_errors.values().any(|v| *v == "服务尚未就绪") {
            self.handle.update(|s, _| s.retry_shortcuts());
        }
        if self.prefs.tray {
            self.toggle_tray();
        }
        match self.wake {
            standby::Wake::Clipboard(target) => {
                self.open_clips(tx);
                self.clips.target = target;
            }
            standby::Wake::Settings => self.show_settings(tx),
            standby::Wake::Index => self.enter_settings(1, tx),
            _ if self.can_hide()
                && !(self.low_memory && self.prefs.standby)
                && std::env::args_os().any(|a| a == "--background") =>
            {
                self.hide()
            }
            _ => {}
        }
    }
    pub(super) fn tray_ready(&self) -> bool {
        self.tray.is_some()
    }
    pub(super) fn can_hide(&self) -> bool {
        !self.shortcut_error || self.tray_ready()
    }
    pub(super) fn toggle_tray(&mut self) -> bool {
        if self.tray.take().is_some() {
            self.prefs.tray = false;
            return true;
        }
        self.tray = integration::tray(self.handle.waker()).ok();
        if self.tray.is_none() {
            self.settings_error = "托盘图标注册失败";
            return false;
        }
        self.prefs.tray = true;
        true
    }
    pub(super) fn retry_shortcuts(&mut self) {
        for i in self.prefs.global_keys() {
            if !self.bindings.contains_key(&i) && !self.prefs.keys[i].is_empty() {
                self.retry_binding(i);
            }
        }
    }

    pub(super) fn retry_binding(&mut self, i: usize) {
        let key = self.prefs.keys[i].clone();
        if let Err(error) = self.bind(i, &key) {
            self.binding_errors.insert(i, shortcut_reason(&error));
            if i == 0 {
                self.shortcut_error = true;
            }
        }
    }

    fn register(&mut self, key: &str) -> Result<cpui::Shortcut, cpui_desktop::Error> {
        if self.keys.is_none() {
            self.keys = Some(integration::Keys::new(self.handle.waker())?);
        }
        self.keys.as_mut().unwrap().register(key)
    }
    pub(super) fn desktop_action(&mut self, action: Action, tx: &mut Tx) {
        match action {
            Action::Search => self.show(tx),
            Action::Clipboard => self.open_clips(tx),
            Action::Screenshot => self.screenshot(),
            Action::Settings | Action::Index => {
                if tx.window_visible() {
                    self.handle.show();
                } else {
                    self.show(tx);
                }
                self.enter_settings(usize::from(action == Action::Index), tx);
            }
            Action::Quit => self.handle.quit(),
            Action::Direct(n) => {
                if let Some(p) = self.prefs.direct.get(n).cloned() {
                    self.launch(&p)
                }
            }
        }
    }
    pub(super) fn unregister(&mut self, id: cpui::Shortcut) {
        if let Some(keys) = self.keys.as_mut() {
            keys.unregister(id);
        }
    }
    pub(super) fn bind(&mut self, i: usize, key: &str) -> Result<(), cpui_desktop::Error> {
        let id = self.register(key)?;
        self.binding_errors.remove(&i);
        if let Some(old) = self.bindings.insert(i, id) {
            self.unregister(old);
        }
        if i == 0 {
            self.shortcut_error = false;
        }
        Ok(())
    }
    pub(super) fn start_watch(&mut self, roots: &[(PathBuf, bool)]) {
        let paths: Vec<_> = roots.iter().map(|r| r.0.clone()).collect();
        if self.watched == paths
            && (paths.is_empty() || self.watcher.is_some())
            && !self.watch_incomplete
        {
            return;
        }
        self.watch_incomplete = false;
        self.watched = paths;
        self.watcher = None;
        if roots.is_empty() {
            return;
        }
        let (send, recv) = std::sync::mpsc::sync_channel(32768);
        let overflow = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lost = overflow.clone();
        let Ok(mut watcher) = notify::recommended_watcher(move |event| {
            if send.try_send(event).is_err() {
                lost.store(true, std::sync::atomic::Ordering::Release);
            }
        }) else {
            return;
        };
        let mut any = false;
        for (p, menu) in roots {
            let ok = watcher
                .watch(
                    p,
                    if self.deferred && !menu {
                        notify::RecursiveMode::NonRecursive
                    } else {
                        notify::RecursiveMode::Recursive
                    },
                )
                .is_ok();
            any |= ok;
            self.watch_incomplete |= !ok;
        }
        if !any {
            return;
        }
        self.watcher = Some(watcher);
        let handle = self.handle.clone();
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
                handle.update(move |s, _| {
                    if full || s.watched.iter().any(|p| paths.contains(p)) {
                        // Avoid restarting a large scan indefinitely on busy volumes.
                        s.watch_incomplete = true;
                    }
                    if !paths.is_empty()
                        && let Some(worker) = &s.worker
                    {
                        let _ = worker.send(index::Request::Changed(paths.into_iter().collect()));
                    }
                });
            }
        });
    }
}

pub(super) fn shortcut_reason(error: &cpui_desktop::Error) -> &'static str {
    match error {
        cpui_desktop::Error::Taken => "已被占用",
        cpui_desktop::Error::Unsupported => "组合键无效",
        cpui_desktop::Error::Unavailable(_) => "服务尚未就绪",
        _ => "系统注册失败",
    }
}
pub(super) fn screen_clip(mode: CaptureMode) -> bool {
    std::env::current_exe()
        .and_then(|exe| {
            std::process::Command::new(exe)
                .arg(match mode {
                    CaptureMode::Recordings => "--possu-recordings",
                    CaptureMode::Screenshot => "--possu-capture",
                    CaptureMode::Sampler => "--possu-sampler",
                    CaptureMode::Ruler => "--possu-ruler",
                })
                .spawn()
        })
        .is_ok()
}

pub(super) use possu_platform::shell::shell_open;
