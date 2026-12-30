//! CPUI event loop bridge. Workers send data and wake the UI without polling.
use super::*;
use cpui::{AppControl, Window};
#[cfg(feature = "windows-integration")]
mod keyboard;
#[cfg(feature = "windows-integration")]
use keyboard::animations_enabled;
use std::sync::{Arc, OnceLock, mpsc};
type PickCallback =
    Box<dyn FnOnce(&mut Launcher, std::io::Result<Option<PathBuf>>, &mut Tx) + Send>;
type Task = Box<dyn FnOnce(&mut Launcher, &mut Tx) + Send>;
pub(super) enum Event {
    Update(Task),
    Show,
    #[cfg(feature = "windows-integration")]
    Animations(bool),
    Hide,
    Quit,
}
#[derive(Clone)]
pub struct AppHandle {
    sender: mpsc::Sender<Event>,
    wake: Arc<OnceLock<cpui::Waker>>,
}
pub(super) fn channel() -> (AppHandle, mpsc::Receiver<Event>) {
    let (sender, rx) = mpsc::channel();
    (
        AppHandle {
            sender,
            wake: Default::default(),
        },
        rx,
    )
}
impl AppHandle {
    #[cfg(feature = "windows-integration")]
    pub(super) fn standby_waker(&self, idle: cpui::Waker) -> cpui::Waker {
        // CPUI binds a mailbox once. Switch the destination when the UI mounts.
        let active = self.wake.clone();
        cpui::Waker::new(move || active.get().unwrap_or(&idle).wake())
    }
    pub fn waker(&self) -> cpui::Waker {
        self.wake.get().expect("window mounted").clone()
    }
    fn send(&self, event: Event) {
        if self.sender.send(event).is_ok()
            && let Some(w) = self.wake.get()
        {
            w.wake()
        }
    }
    pub fn update(&self, f: impl FnOnce(&mut Launcher, &mut Tx) + Send + 'static) {
        self.send(Event::Update(Box::new(f)))
    }
    pub fn show(&self) {
        self.send(Event::Show)
    }
    pub fn hide(&self) {
        self.send(Event::Hide)
    }
    pub fn quit(&self) {
        self.send(Event::Quit)
    }
}
#[derive(PartialEq)]
pub enum Key {
    Text(String),
    Enter,
    Tab,
    Function(u8),
    Escape,
    PageDown,
    PageUp,
    Left,
    Right,
    Down,
    Up,
}
pub struct KeyEvent {
    pub key: Key,
    pub mods: cpui::Mods,
    pub logo: bool,
}
fn convert(short: cpui::Shortcut) -> Option<KeyEvent> {
    use cpui::{Key as K, KeyCode::*};
    let key = match short.key {
        Char(c) => Key::Text(c.to_string()),
        Named(K::Space) => Key::Text(" ".into()),
        Named(K::Enter) => Key::Enter,
        Named(K::Tab) => Key::Tab,
        Named(K::Escape) => Key::Escape,
        Named(K::PageUp) => Key::PageUp,
        Named(K::PageDown) => Key::PageDown,
        Named(K::Left) => Key::Left,
        Named(K::Right) => Key::Right,
        Named(K::Up) => Key::Up,
        Named(K::Down) => Key::Down,
        Named(k) => Key::Function(
            ([
                K::F1,
                K::F2,
                K::F3,
                K::F4,
                K::F5,
                K::F6,
                K::F7,
                K::F8,
                K::F9,
                K::F10,
                K::F11,
                K::F12,
            ]
            .iter()
            .position(|x| *x == k)?
                + 1) as u8,
        ),
    };
    let logo = short.mods.cmd;
    Some(KeyEvent {
        key,
        mods: short.mods,
        logo,
    })
}
#[derive(Default)]
pub struct Tx {
    pub lifted: Option<String>,
    #[cfg(feature = "visual-test")]
    pub opened: Vec<std::path::PathBuf>,
    #[cfg(feature = "visual-test")]
    pub copied: Option<String>,
    #[cfg(feature = "visual-test")]
    pub copied_item: Option<possu_platform::clipboard::Content>,
    #[cfg(feature = "visual-test")]
    pub targets: std::collections::HashMap<String, (f32, f32)>,
    pub focus: Option<String>,
    pub scroll: Option<String>,
    size: Option<(f32, f32)>,
    tasks: Vec<Task>,
    picker: Option<(dialogs::Picker, PickCallback)>,
    #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
    popup: possu_platform::popup::Popup,
    #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
    scale: f32,
    #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
    blur_when_focused: bool,
    hidden: bool,
    pub block_text: bool,
    pub query_selected: bool,
    pub editing_query: bool,
    pub caret: Option<usize>,
    pub double_click: bool,
    #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
    simulate_chord: Option<bool>,
    repeat: bool,
}
impl Tx {
    pub fn window_visible(&self) -> bool {
        !self.hidden
    }
    pub fn key_repeat(&self) -> bool {
        self.repeat
    }
    pub fn focus(&mut self, key: &str, _: bool) {
        self.focus = Some(key.into())
    }
    pub fn scroll_into_view(&mut self, key: impl Into<String>) {
        self.scroll = Some(key.into())
    }
    pub fn resize_window(&mut self, size: (f32, f32)) {
        self.size = Some(size)
    }
    pub fn copy(&mut self, text: &str) -> std::io::Result<()> {
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            self.copied = Some(text.to_owned());
            return Ok(());
        }
        possu_platform::clipboard::copy(text)
    }
    pub fn copy_then(
        &mut self,
        content: possu_platform::clipboard::Content,
        then: impl FnOnce(&mut Launcher, std::io::Result<()>, &mut Tx) + Send + 'static,
    ) {
        self.tasks.push(Box::new(move |s, tx| {
            let result = match &content {
                possu_platform::clipboard::Content::Text(text) => tx.copy(text),
                #[cfg(feature = "visual-test")]
                _ if crate::visual() => {
                    tx.copied_item = Some(content);
                    Ok(())
                }
                _ => possu_platform::clipboard::copy_content(&content),
            };
            then(s, result, tx);
        }))
    }
    fn pick(
        &mut self,
        folder: bool,
        then: impl FnOnce(&mut Launcher, std::io::Result<Option<PathBuf>>, &mut Tx) + Send + 'static,
    ) {
        let mode = if folder {
            dialogs::Mode::Folder
        } else {
            dialogs::Mode::Open
        };
        self.picker = Some((dialogs::Picker::new(mode), Box::new(then)));
    }
    pub fn open_folder(
        &mut self,
        then: impl FnOnce(&mut Launcher, std::io::Result<Option<PathBuf>>, &mut Tx) + Send + 'static,
    ) {
        self.pick(true, then)
    }
    pub fn open_file(
        &mut self,
        then: impl FnOnce(&mut Launcher, std::io::Result<Option<PathBuf>>, &mut Tx) + Send + 'static,
    ) {
        self.pick(false, then)
    }
}

struct HeightChange {
    start: std::time::Instant,
    from: f32,
    to: f32,
    width: f32,
}
struct Host {
    #[cfg(feature = "windows-integration")]
    keyboard: keyboard::Keyboard,
    resize: Option<HeightChange>,
    picker_sized: Option<(f32, f32)>,
    animations: bool,
    motion: motion::Motion,
    state: Launcher,
    rx: mpsc::Receiver<Event>,
    tx: Tx,
    focused: bool,
}
impl Launcher {
    fn hide_on_blur(&mut self) -> bool {
        let capture = self
            .capture_handoff
            .take()
            .is_some_and(system::CaptureHandoff::active);
        !capture && self.settings.is_none() && self.prefs.hide_blur && self.can_hide()
    }
}
impl Host {
    // CPUI owns the window. Keep the anchor, animation and work area in
    // logical units so the same transition also works across DPI changes.
    fn advance_size(&mut self, ui: &mut cpui::Ui<'_>) {
        if crate::visual() && std::env::var_os("POSSU_LIVE_FIXTURE").is_none() {
            return;
        }
        // A picker replaces the settings page. Change both dimensions together
        // so the fixed-size client never sits inside an animated settings frame.
        let picking = self.tx.picker.as_ref().map(|_| {
            dialogs::size_for(ui.window_monitor().map(|m| (m.work_area.w, m.work_area.h)))
        });
        if picking != self.picker_sized {
            self.picker_sized = picking;
            self.resize = None;
            self.tx.size = None;
            let (w, h) = picking.unwrap_or_else(|| self.state.page_size());
            let (old_w, old_h) = ui.window_size();
            if let Some((x, y)) = ui.window_position() {
                let mut left = x + (old_w - w) / 2.;
                let mut top = y + (old_h - h) / 2.;
                if let Some(m) = ui.window_monitor() {
                    let area = m.work_area;
                    left = left.min(area.x + area.w - w).max(area.x);
                    top = top.min(area.bottom() - h).max(area.y);
                }
                ui.set_window_position(left, top);
            }
            ui.set_window_size(w, h);
            ui.request_repaint();
            return;
        }
        if picking.is_some() {
            self.tx.size = None;
            return;
        }
        if let Some((width, to)) = self.tx.size.take() {
            let (old, from) = ui.window_size();
            if !self
                .resize
                .as_ref()
                .is_some_and(|r| r.width == width && r.to == to)
            {
                if let Some((x, y)) = ui.window_position() {
                    let top = ui.window_monitor().map_or(y, |m| {
                        let area = m.work_area;
                        y.min(area.bottom() - to).max(area.y)
                    });
                    if (old - width).abs() >= 0.5 || top != y {
                        ui.set_window_position(x + (old - width) / 2., top);
                    }
                }
                self.resize = None;
                if self.animations
                    && self.focused
                    && self.tx.window_visible()
                    && (from - to).abs() >= 0.5
                {
                    self.resize = Some(HeightChange {
                        start: std::time::Instant::now(),
                        from,
                        to,
                        width,
                    });
                } else {
                    ui.set_window_size(width, to);
                }
            }
        }
        let Some(change) = &self.resize else { return };
        let ms = change.start.elapsed().as_secs_f32() * 1000.;
        let done = ms >= 150. || !self.animations || !self.tx.window_visible();
        let t = if done {
            1.
        } else {
            cpui::Easing::CubicBezier(0.22, 1., 0.36, 1.).at(ms / 150.)
        };
        ui.set_window_size(change.width, change.from + (change.to - change.from) * t);
        if done {
            self.resize = None;
        } else {
            ui.request_repaint();
        }
    }
    fn flush(&mut self) {
        for task in std::mem::take(&mut self.tx.tasks) {
            task(&mut self.state, &mut self.tx)
        }
    }
}
impl cpui::App for Host {
    fn update(&mut self, app: &mut AppControl<'_>) {
        // A hidden window stays in CPUI’s list. A closed one cannot be shown again.
        if app.windows().is_empty() {
            app.quit();
            return;
        }
        self.tx.hidden = !app.is_window_visible(Window::MAIN);
        self.state.handle.wake.get_or_init(|| app.waker());
        let s = &mut self.state;
        if s.mounted
            && let Some(endpoint) = &s.instance
        {
            match instance::requested(endpoint) {
                instance::Request::Stop => {
                    app.quit();
                    return;
                }
                instance::Request::Show => {
                    s.retry_shortcuts();
                    s.show(&mut self.tx);
                }
                instance::Request::None => {}
            }
        }
        for action in integration::actions(s.keys.as_ref(), &s.bindings, s.tray.as_ref()) {
            s.desktop_action(action, &mut self.tx);
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Update(f) => f(&mut self.state, &mut self.tx),
                Event::Show => {
                    self.animations = animations_enabled();
                    self.state.capture_handoff = None;
                    // CPUI gives a restored window the keyboard on show. Request
                    // activation separately only for an already visible window.
                    if self.tx.hidden {
                        self.focused = false;
                        app.show_window(Window::MAIN);
                    } else {
                        app.focus_window(Window::MAIN);
                    }
                    self.tx.hidden = false;
                    let target = if self.state.settings.is_some() {
                        "preferences"
                    } else {
                        "search"
                    };
                    self.tx.focus(target, false);
                }
                #[cfg(feature = "windows-integration")]
                Event::Animations(enabled) => self.animations = enabled,
                Event::Hide => {
                    self.tx.picker = None;
                    self.state.clips.cancel_confirmation();
                    self.motion = Default::default();
                    self.state.capture_handoff = None;
                    self.tx.hidden = true;
                    app.hide_window(Window::MAIN);
                    self.focused = false;
                }
                Event::Quit => {
                    app.quit();
                    return;
                }
            }
        }
        self.flush();
    }
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
        if crate::visual() && std::env::var_os("POSSU_LIVE_FIXTURE").is_some() {
            self.tx.scale = ui.scale_factor();
            self.tx.popup.attach(ui);
        }
        if self.state.settings.is_none() {
            self.tx.picker = None;
        }
        self.advance_size(ui);
        let sys = ui.theme().is_dark();
        let s = &mut self.state;
        let tx = &mut self.tx;
        // CPUI reports logical units, including on mixed-DPI desktops.
        if let Some(monitor) = ui.window_monitor() {
            let area = (monitor.work_area.w, monitor.work_area.h);
            if s.work_area != Some(area) {
                let previous = s.page_size();
                s.work_area = Some(area);
                if s.page_size() != previous {
                    s.sync_size(tx);
                }
            }
        }
        s.handle.wake.get_or_init(|| ui.waker());
        if !s.mounted && !crate::visual() {
            s.mount(tx);
            // A launch may already be queued before the first mailbox waker.
            if s.instance.is_some() {
                ui.request_repaint();
            }
        }
        if let Some((picker, _)) = tx.picker.as_mut() {
            let dark = match s.prefs.theme {
                1 => true,
                2 => sys,
                _ => false,
            };
            picker.ui(ui, dark);
            if let Some(result) = picker.take_result() {
                let (_, callback) = tx.picker.take().unwrap();
                ui.clear_focus();
                callback(s, Ok(result.map(|d| d.0)), tx);
                ui.request_repaint();
            }
            return;
        }
        let focused = ui.window_focused();
        #[cfg(not(feature = "windows-integration"))]
        {
            tx.repeat = false;
        }
        if self.focused && !focused {
            s.clips.cancel_confirmation();
        }
        if self.focused && !focused && s.hide_on_blur() {
            s.clear_clips();
            s.hide();
        }
        self.focused = focused;
        #[cfg(all(feature = "visual-test", feature = "windows-integration"))]
        if focused && std::mem::take(&mut tx.blur_when_focused) {
            assert!(tx.window_visible());
            tx.popup.blur();
        }
        tx.block_text = false;
        #[cfg(feature = "windows-integration")]
        let keys = self.keyboard.sample(s, ui, focused, tx);
        #[cfg(feature = "windows-integration")]
        {
            tx.repeat &= keys.enter;
            if keys.hint {
                s.settings_error = "按住 Ctrl + Alt，再按字母、数字或功能键，Esc 取消";
            }
            if let Some(event) = keys.fallback.as_ref() {
                s.settings_key(event, tx);
                tx.block_text = true;
            }
        }
        let was_modal = s.clips.bin_open();
        if was_modal {
            ui.clear_focus();
            tx.block_text = true;
        }
        for short in ui.input().shortcuts.clone() {
            if was_modal != s.clips.bin_open() {
                break;
            }
            if let Some(e) = convert(short) {
                #[cfg(feature = "windows-integration")]
                let e = keys.augment(e);
                let handled = if s.settings.is_some() {
                    s.settings_key(&e, tx)
                } else {
                    s.key(&e, tx)
                };
                if handled {
                    if e.key == Key::Enter {
                        tx.repeat = true;
                    }
                    if let cpui::KeyCode::Named(k) = short.key {
                        ui.take_key(k);
                    } else {
                        tx.block_text = true;
                    }
                    ui.request_repaint();
                }
            }
        }

        if s.settings == Some(4) && !crate::visual() {
            if s.resources.stop.is_none() {
                settings::resources::mount(s, tx);
            }
        } else {
            s.resources.stop = None;
        }
        if tx.focus.as_deref() == Some("preferences") {
            ui.clear_focus();
            tx.focus = None;
        }
        s.check_clip_qr();
        self.motion.update(s, ui, self.animations);
        let dark = match s.prefs.theme {
            1 => true,
            2 => sys,
            _ => false,
        };
        if let Some((until, _)) = s.copy_feedback {
            if let Some(delay) = until.checked_duration_since(std::time::Instant::now()) {
                ui.request_repaint_after(delay);
            } else {
                s.copy_feedback = None;
            }
        }
        tx.query_selected = false;
        let root = if s.clips.bin_open() {
            s.bin_dialog(dark, &mut self.motion)
        } else {
            ui::view(s, dark, &mut self.motion)
        };
        if s.settings.is_some() && self.motion.settings.needs_frame() {
            ui.request_repaint();
        }
        // Preserve the grayscale glyphs of the previous layered surface on an opaque window.
        ui.set_text_antialias(
            if cfg!(feature = "windows-integration")
                || (s.settings.is_none() && (!s.clips.active || s.clips.bin_open()))
            {
                cpui::TextAntialias::Grayscale
            } else {
                cpui::TextAntialias::System
            },
        );
        let mut theme = ui::native_theme(dark);
        if !self.animations {
            theme.motion = 0.;
        }
        if self.motion.fast() {
            theme.motion_effects.scroll = false;
        }
        ui.with_theme(theme, |ui| root.draw(ui, s, tx, false));
        self.flush();
        if self.tx.picker.is_some() || self.tx.size.is_some() || !self.tx.tasks.is_empty() {
            ui.request_repaint();
        }
    }
}
pub(super) fn fonts() -> cpui::FontSet {
    // Use the same font family for all native pages, including input fields.
    // CPUI resolves sibling weights from the supplied bytes, without installing fonts.
    let mut fonts = cpui::FontSet::default();
    use possu_core::brand;
    fonts.ui = [
        brand::harmony_regular(),
        brand::harmony_medium(),
        brand::harmony_bold(),
    ]
    .into_iter()
    .map(cpui::FontSpec::Bytes)
    .collect();
    dialogs::register_fonts(&mut fonts);
    fonts
}
pub(super) fn run(state: Launcher, rx: mpsc::Receiver<Event>) {
    let size = state.page_size();
    let fonts = fonts();
    let options = cpui::Options::new("Possu")
        .fonts(fonts)
        .size(size.0, size.1)
        .centered()
        .decorations(false)
        // Layered winit windows can draw a system caption over the search field.
        .transparent(false)
        .always_on_top(true)
        .resizable(false)
        .icon(integration::icon());
    let tx = Tx::default();
    #[cfg(feature = "visual-test")]
    let tx = if crate::visual() && fixtures::screen() == "learning" {
        let mut tx = tx;
        tx.scroll_into_view("learning-clear");
        tx
    } else {
        tx
    };
    #[cfg(feature = "windows-integration")]
    let _motion_subscription = (!crate::visual()).then(|| {
        let handle = state.handle.clone();
        mundy::Preferences::subscribe(
            mundy::Interest::ReducedMotion,
            move |prefs: mundy::Preferences| {
                handle.send(Event::Animations(!prefs.reduced_motion.is_reduce()))
            },
        )
    });
    let app = Host {
        #[cfg(feature = "windows-integration")]
        keyboard: Default::default(),
        resize: None,
        picker_sized: None,
        animations: animations_enabled(),
        motion: Default::default(),
        state,
        rx,
        tx,
        focused: false,
    };
    #[cfg(feature = "visual-test")]
    if crate::visual() {
        if std::env::var_os("POSSU_LIVE_FIXTURE").is_none() {
            return capture(app, size, &options.fonts);
        }
        #[cfg(not(feature = "windows-integration"))]
        {
            let handle = app.state.handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(6));
                handle.quit()
            });
        }
        #[cfg(feature = "windows-integration")]
        {
            // Bound the lifetime of the foreground fixture without touching other instances.
            let handle = app.state.handle.clone();
            std::thread::spawn(move || {
                let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
                if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("browse") {
                    fixtures::browse_live(&handle);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("preview-sizes") {
                    pause(350);
                    handle.update(|s, tx| {
                        let root = PathBuf::from(std::env::var_os("POSSU_PREVIEW_ROOT").unwrap());
                        s.query.clear();
                        s.entries = vec![
                            Entry::new(root.join("Demo.exe"), Kind::App),
                            Entry::new(root.join("Projects"), Kind::Folder),
                        ];
                        s.hits = vec![0, 1];
                        s.matches = [0, 1, 0, 1];
                        s.selected = 0;
                        assert!(s.key(
                            &KeyEvent {
                                key: Key::Tab,
                                mods: Default::default(),
                                logo: false
                            },
                            tx
                        ));
                    });
                    pause(1500);
                    handle.update(|s, tx| {
                        assert_eq!(s.preview_size.as_deref(), Some("2.0 KB"));
                        for key in [Key::Down, Key::Up, Key::Down] {
                            assert!(s.key(
                                &KeyEvent {
                                    key,
                                    mods: Default::default(),
                                    logo: false
                                },
                                tx
                            ));
                        }
                    });
                    pause(1800);
                    handle.update(|s, tx| {
                        assert_eq!(s.preview_size.as_deref(), Some("3.0 KB"));
                        s.toggle_preview(tx);
                        assert!(!s.preview && s.preview_job.is_none());
                    });
                    pause(200);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("settings-picker") {
                    pause(750);
                    handle.update(|s, tx| {
                        assert!(s.settings.is_some());
                        tx.pick(s.settings == Some(1), |_, _, _| {});
                        if std::env::var_os("POSSU_STITCH_PICKER").is_some() {
                            tx.picker.as_mut().unwrap().0 = dialogs::fixture::Scene::new().0;
                        } else if let Some(root) = std::env::var_os("POSSU_DIALOG_FIXTURE") {
                            tx.picker.as_mut().unwrap().0.load(root.into());
                        }
                    });
                    pause(8000);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("page-motion") {
                    pause(650);
                    for step in 0..4 {
                        handle.update(move |s, tx| match step {
                            0 | 3 => s.toggle_preview(tx),
                            1 => s.show_settings(tx),
                            _ => {
                                s.settings_key(
                                    &KeyEvent {
                                        key: Key::Escape,
                                        mods: Default::default(),
                                        logo: false,
                                    },
                                    tx,
                                );
                            }
                        });
                        pause(550);

                        handle.update(|s, tx| {
                            let scale = tx.scale;
                            let (w, h) = s.page_size();
                            assert_eq!(
                                tx.popup.bounds(),
                                ((w * scale).round() as i32, (h * scale).round() as i32)
                            );
                        });
                    }
                    pause(300);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("ctrl-alt") {
                    pause(500);
                    handle.update(|s, tx| {
                        assert_eq!(s.settings, Some(2));
                        s.record(7, tx);
                    });
                    pause(250);

                    for letter in [false, true] {
                        handle.update(move |s, tx| {
                            if letter {
                                assert_eq!(s.recording, Some(7));
                                assert!(s.settings_error.contains("Ctrl + Alt"));
                            }
                            tx.simulate_chord = Some(letter);
                        });
                        pause(450);
                    }
                    handle.update(|s, _| {
                        assert_eq!(s.prefs.keys[7], "Ctrl+Alt+A", "{}", s.settings_error);
                        assert_eq!(s.recording, None);
                        let key = s.bindings.remove(&7).unwrap();
                        s.unregister(key);
                    });
                    pause(200);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("corners") {
                    pause(700);

                    handle.update(|_, tx| tx.popup.backdrop());
                    pause(2000);
                    handle.update(|_, tx| tx.popup.check_corners());
                    pause(3500);
                } else if std::env::var_os("POSSU_LIVE_FIXTURE").as_deref()
                    == Some(std::ffi::OsStr::new("move"))
                {
                    pause(500);
                    handle.update(|s, _| {
                        s.prefs.hide_blur = false;
                        s.handle.show();
                    });
                    pause(1000);
                    handle.update(|_, tx| tx.popup.activate_fixture());
                    pause(200);
                    handle.update(|_, tx| {
                        assert!(tx.window_visible());
                        tx.popup.press_header()
                    });
                    pause(100);
                    handle.update(|_, tx| {
                        assert!(tx.window_visible());
                        tx.popup.move_header()
                    });
                    pause(250);
                    handle.update(|_, tx| tx.popup.release_header());
                    pause(300);
                    handle.update(|s, _| s.handle.show());
                    pause(500);
                    handle.update(|s, tx| {
                        s.prefs.hide_blur = true;
                        tx.blur_when_focused = true;
                        tx.popup.activate_fixture();
                    });
                    pause(1200);
                    handle.update(|s, tx| {
                        assert!(!tx.blur_when_focused, "CPUI did not acquire focus");
                        tx.popup.close_auxiliary();
                        assert!(!tx.window_visible(), "blur did not hide the window");
                        s.handle.show();
                    });
                    pause(1500);
                    handle.update(|_, tx| assert!(tx.window_visible()));
                    pause(3600);
                } else if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("screenshot") {
                    pause(1500);
                    handle.update(|s, _| {
                        s.prefs.hide_blur = false;
                        s.handle.show();
                    });
                    pause(500);
                    handle.update(|s, tx| {
                        s.prefs.hide_blur = true;
                        assert!(tx.window_visible());
                        s.query = TextEdit::new("截图");
                        s.tab = 0;
                        s.search();
                        tx.popup.activate_fixture();
                        assert_eq!(s.command_count(), 2);
                        s.open(tx);
                        assert_eq!(s.notice, "fixture-capture");
                        s.selected = 1;
                        s.notice = "";
                    });
                    pause(500);
                    handle.update(|s, tx| {
                        assert_eq!(s.selected, 1);
                        s.desktop_action(
                            integration::Action::Command(crate::commands::Command::Screenshot),
                            tx,
                        );
                        assert_eq!(s.notice, "fixture-capture");
                        s.notice = "";
                        tx.popup.blur();
                    });
                    pause(700);
                    handle.update(|s, tx| {
                        assert!(tx.window_visible());
                        assert!(
                            s.capture_handoff.is_none(),
                            "expected the capture to receive focus"
                        );
                        assert_eq!(s.query.text, "截图");
                        assert_eq!(s.selected, 1);
                        tx.popup.close_auxiliary();
                        s.handle.show();
                    });
                    pause(700);
                    handle.update(|_, tx| {
                        tx.popup.activate_fixture();
                        tx.popup.blur();
                    });
                    pause(700);
                    handle.update(|s, tx| {
                        assert!(!tx.window_visible());
                        tx.popup.close_auxiliary();
                        s.desktop_action(
                            integration::Action::Command(crate::commands::Command::Screenshot),
                            tx,
                        );
                    });
                    pause(500);
                    handle.update(|_, tx| assert!(!tx.window_visible()));
                    pause(400);
                } else if matches!(
                    std::env::var("POSSU_LIVE_FIXTURE").as_deref(),
                    Ok("sampler" | "ruler")
                ) {
                    pause(3500);
                    // A previous foreground window can take focus while the fixture starts.
                    // Bring up the launcher as the user would before invoking a command.
                    handle.show();
                    pause(1000);
                    handle.update(|s, tx| {
                        assert!(tx.window_visible());
                        if fixtures::screen() == "ruler" {
                            assert_eq!(s.commands(), &[crate::commands::Command::Ruler]);
                        } else {
                            assert_eq!(s.commands(), &[crate::commands::Command::Sampler]);
                        }
                        assert_eq!(s.selected, 0);
                        s.open(tx);
                    });
                    pause(600);
                    handle.update(|s, tx| {
                        assert_eq!(s.notice, "fixture-hidden");
                        assert!(!tx.window_visible());
                        s.show(tx);
                    });
                    pause(500);
                    handle.update(|_, tx| assert!(tx.window_visible()));
                    pause(400);
                } else {
                    pause(9000);
                }
                handle.quit();
            });
        }
    }
    // CPUI owns the window and event loop.
    if let Err(e) = cpui::run(options, app) {
        eprintln!("CPUI: {e}");
    }
}

#[cfg(feature = "visual-test")]
fn capture(mut app: Host, size: (f32, f32), fonts: &cpui::FontSet) {
    let arg = |flag: &str| std::env::args_os().skip_while(|a| a != flag).nth(1);
    let mut ctx = cpui::Context::new(ui::native_theme(false));
    let screen = fixtures::screen();
    if matches!(
        screen.as_str(),
        "stitch-picker" | "picker-small" | "picker-client" | "picker-client-2x"
    ) {
        let mut scene = dialogs::fixture::Scene::new();
        let (w, h, scale) = match screen.as_str() {
            "picker-small" => (720., 480., 1.),
            "picker-client" => (dialogs::SIZE.0, dialogs::SIZE.1, 1.),
            "picker-client-2x" => (dialogs::SIZE.0, dialogs::SIZE.1, 2.),
            _ => (1280., 1024., 2.),
        };
        let mut target = cpui::Offscreen::with_fonts(w, h, scale, fonts).unwrap();
        for _ in 0..3 {
            ctx.frame(&mut target, &mut scene);
        }
        write_snapshot(&target, arg("--snap").unwrap());
        return;
    }
    let mut buf = cpui::Offscreen::with_fonts(size.0, size.1, 1., fonts).unwrap();
    let mut now = std::time::Instant::now();
    let mut frame = 0;
    ctx.input.time = Some(now);
    for _ in 0..3 {
        ctx.frame(&mut buf, &mut app);
    }
    if let Some(script) = arg("--script") {
        let script: serde_json::Value =
            serde_json::from_slice(&std::fs::read(script).unwrap()).unwrap();
        let context = |s: &Launcher| {
            (
                s.query.text.clone(),
                s.tab,
                s.page,
                s.selected,
                s.preview,
                s.clips.active,
                s.clips.current(),
                s.selected_hit().map(|&i| s.entries[i].path.clone()),
                s.seq,
            )
        };
        let mut saved = None;
        for e in script["events"].as_array().unwrap() {
            match e["type"].as_str().unwrap() {
                "frames" => {
                    for _ in 0..e["count"].as_u64().unwrap() {
                        now += std::time::Duration::from_millis(20);
                        ctx.input.time = Some(now);
                        ctx.frame(&mut buf, &mut app);
                        if let Some(dir) = arg("--frames-dir") {
                            write_snapshot(
                                &buf,
                                std::path::PathBuf::from(dir).join(format!("{frame:04}.png")),
                            );
                        }
                        frame += 1;
                    }
                }
                "check-transition" => {
                    assert_eq!(app.motion.switching(), e["moving"].as_bool().unwrap());
                    if let Some(preview) = e["preview"].as_bool() {
                        assert_eq!(app.state.preview, preview);
                    }
                }
                "check-page" => {
                    assert!(app.state.settings.is_none());
                    assert_eq!(app.state.clips.active, e["clips"].as_bool().unwrap());
                }
                "check-learning" => {
                    let s = &app.state;
                    assert_eq!(s.settings, Some(0));
                    assert_eq!(
                        format!("{:?}", s.prefs.learning),
                        e["mode"].as_str().unwrap()
                    );
                    assert_eq!(s.learning.confirm, e["confirm"] == true);
                    if e["cleared"] == true {
                        assert_eq!(s.learning.status, "已清除本机搜索习惯学习数据");
                    }
                }
                "check-settings" => {
                    let s = &app.state;
                    assert_eq!(s.settings, Some(e["section"].as_u64().unwrap() as usize));
                    for (name, actual) in [
                        ("compact", s.prefs.compact),
                        ("keep", s.prefs.keep_query),
                        ("low-memory", s.prefs.low_memory),
                        ("active-low-memory", s.low_memory),
                        ("standby", s.prefs.standby),
                        ("release-search", s.prefs.release_search),
                        ("unload-idle", s.prefs.unload_idle),
                    ] {
                        if let Some(expected) = e[name].as_bool() {
                            assert_eq!(actual, expected, "{name}");
                        }
                    }
                    if let Some(theme) = e["theme"].as_u64() {
                        assert_eq!(s.prefs.theme, theme as usize);
                    }
                }
                "animations" => app.animations = e["enabled"].as_bool().unwrap(),
                "check-tab" => {
                    assert_eq!(app.state.tab, e["index"].as_u64().unwrap() as usize);
                }
                "check-open" => {
                    let opened = std::mem::take(&mut app.tx.opened);
                    if let Some(index) = e["index"].as_u64() {
                        let entry = &app.state.entries[app.state.hits[index as usize]];
                        assert_eq!(opened.as_slice(), std::slice::from_ref(&entry.path));
                    } else {
                        assert!(opened.is_empty());
                    }
                }
                "check-monitor" => assert_eq!(app.state.prefs.auto_clipboard, e["enabled"] == true),
                "check-clip" | "check-tool" => {
                    let pos = e["index"].as_u64().unwrap() as usize;
                    if e["type"] == "check-tool" {
                        assert_eq!(app.state.transform.as_ref().unwrap().motion_state().1, pos);
                    } else {
                        assert!(app.state.clips.active);
                        assert_eq!(app.state.clips.motion_state().1, pos);
                        assert_eq!(
                            app.state.clips.current(),
                            e["item"].as_u64().map(|i| i as usize)
                        );
                    }
                    let row = app.motion.row(pos);
                    if let Some(fast) = e["fast"].as_bool() {
                        assert_eq!(app.motion.fast(), fast);
                    }
                    if e["moving"] == true {
                        assert!(row.zoom > 0. && row.zoom < 1.);
                    }
                    if e["settled"] == true {
                        assert_eq!(row.zoom, 1.);
                        assert_eq!(row.fill, 1.);
                    }
                }
                "check-bin" => {
                    assert_eq!(app.state.bin_fixture_status(), e["value"].as_str().unwrap());
                }
                "check-target" => {
                    let pos = e["index"].as_u64().unwrap() as usize;
                    assert_eq!(app.state.selected_hit(), app.state.hits.get(pos));
                    assert_eq!(app.state.selected, pos);
                    if let Some(fast) = e["fast"].as_bool() {
                        assert_eq!(app.motion.fast(), fast);
                    }
                    if e["settled"] == true {
                        assert_eq!(app.motion.row(pos).zoom, 1.);
                    }
                }
                "check-media-copy" => {
                    let i = e["index"].as_u64().unwrap() as usize;
                    assert!(app.state.clips.copied_matches(i, app.tx.copied_item.take()));
                }
                "check-timestamp" => {
                    let state = app.state.transform.as_ref().unwrap();
                    if e["invalid"] == true {
                        assert!(state.result.is_err());
                        assert!(app.tx.copied.is_none());
                    } else {
                        let Ok(possu_plugins::Output::Timestamp(time)) = &state.result else {
                            panic!("expected timestamp")
                        };
                        assert_eq!(time.milliseconds, e["ms"] == true);
                        if e["copied"] == true {
                            assert_eq!(app.tx.copied.as_deref(), Some(time.local.as_str()));
                        }
                    }
                }
                "check-transform" => {
                    if let Some(expected) = e["copied"].as_str() {
                        assert_eq!(app.tx.copied.as_deref(), Some(expected))
                    }
                    let s = &app.state;
                    assert_eq!(s.transform.is_some(), e["active"] == true);
                    assert_eq!(s.query.text, e["text"].as_str().unwrap());
                    if let Some(state) = &s.transform {
                        assert_eq!(
                            state.result.as_ref().unwrap().value(),
                            e["result"].as_str().unwrap()
                        );
                        assert!(s.hits.is_empty());
                    }
                }
                "check-path-copy" => {
                    if let Some(selected) = e["selection"].as_bool() {
                        assert_eq!(app.tx.query_selected, selected);
                    }
                    let actual = app.tx.copied.take();
                    let expected = e["path"]
                        .as_str()
                        .map(|p| p.replace('/', std::path::MAIN_SEPARATOR_STR));
                    assert_eq!(actual, expected);
                    assert_eq!(app.state.preview, e["preview"] == true);
                    assert!(app.tx.opened.is_empty());
                }
                "configure-copy" => {
                    app.state.prefs.disabled_keys[1] = e["disabled"] == true;
                    if let Some(key) = e["key"].as_str() {
                        app.state.prefs.keys[4] = key.to_string()
                    }
                }
                "check-app-path" => {
                    let s = &app.state;
                    let selected = &s.entries[*s.selected_hit().expect("selected namesake")];
                    assert_eq!(selected.name, e["name"].as_str().unwrap());
                    let badge = s.conflict_label(*s.selected_hit().unwrap()).unwrap();
                    assert!(badge.contains(e["part"].as_str().unwrap()), "{badge}");
                }
                "check-pattern" => {
                    let s = &app.state;
                    assert_eq!(s.query_error.is_some(), e["error"] == true);
                    assert_eq!(s.hits.len(), e["count"].as_u64().unwrap() as usize);
                    if let Some(name) = e["first"].as_str() {
                        assert_eq!(s.entries[s.hits[0]].name, name);
                    }
                    if let Some(q) = e["query"].as_str() {
                        assert_eq!(s.query.text, q);
                    }
                }
                "check-selection" => {
                    assert_eq!(app.state.selected, e["index"].as_u64().unwrap() as usize);
                    assert_eq!(app.state.command_count(), 2);
                    assert!(app.state.selected_hit().is_none());
                }
                "check-binding" => {
                    let index = e["index"].as_u64().unwrap() as usize;
                    assert_eq!(app.state.prefs.keys[index], e["value"].as_str().unwrap());
                }
                "check-recording" => {
                    assert_eq!(app.state.settings, Some(2));
                    assert_eq!(app.state.recording, e["index"].as_u64().map(|n| n as usize));
                }
                "check-cancel" => {
                    let s = &mut app.state;
                    let before = (s.prefs.keys.clone(), s.prefs.direct.clone());
                    s.enter_settings(2, &mut app.tx);
                    s.assign("C:/Demo/Unbound.exe".into(), &mut app.tx);
                    assert!(s.recording.is_some());
                    s.enter_settings(0, &mut app.tx);
                    assert_eq!((&s.prefs.keys, &s.prefs.direct), (&before.0, &before.1));
                    assert!(s.recording.is_none());
                }
                "prepare-confirmation" => {
                    if app.state.clips.active {
                        app.state.clips.simulate_confirmation();
                    }
                }
                "remember" => {
                    saved = Some(context(&app.state));
                }
                "settings" => {
                    assert_eq!(app.state.settings, Some(0));
                    assert_eq!(buf.snapshot().width, 1024);
                    assert_eq!(buf.snapshot().height, 760);
                }
                "restored" => {
                    app.state.clips.assert_unconfirmed();
                    assert_eq!(app.state.settings, None);
                    assert_eq!(context(&app.state), saved.take().unwrap());
                    assert_eq!(buf.snapshot().width, size.0 as u32);
                    assert_eq!(buf.snapshot().height, size.1 as u32);
                }
                "pointer" => {
                    ctx.input.pointer = e["x"]
                        .as_f64()
                        .map(|x| (x as f32, e["y"].as_f64().unwrap() as f32));
                }
                "tap" => {
                    let pt = if let Some(key) = e["key"].as_str() {
                        app.tx.targets[key]
                    } else {
                        (
                            e["x"].as_f64().unwrap() as f32,
                            e["y"].as_f64().unwrap() as f32,
                        )
                    };
                    ctx.input.pointer = Some(pt);
                    ctx.input.pressed = true;
                    ctx.input.down = true;
                    ctx.frame(&mut buf, &mut app);
                    ctx.input.down = false;
                    ctx.input.released = true;
                }
                "key" => ctx
                    .input
                    .push_shortcut(cpui::Shortcut::parse(e["name"].as_str().unwrap()).unwrap()),
                "type" => ctx.input.text = e["text"].as_str().unwrap().into(),
                other => panic!("unsupported event {other}"),
            }
            ctx.frame(&mut buf, &mut app);
            if let Some((w, h)) = app.tx.size.take() {
                buf = cpui::Offscreen::with_fonts(w, h, 1., fonts).unwrap();
            }
            ctx.frame(&mut buf, &mut app);
        }
    }
    let ms = arg("--motion-ms")
        .map(|n| n.to_string_lossy().parse().unwrap())
        .unwrap_or(1000);
    ctx.input.time = Some(now + std::time::Duration::from_millis(ms));
    ctx.frame(&mut buf, &mut app);
    write_snapshot(&buf, arg("--snap").unwrap());
}

#[cfg(feature = "visual-test")]
fn write_snapshot(buf: &cpui::Offscreen, path: impl AsRef<std::path::Path>) {
    let snap = buf.snapshot();
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(path).unwrap()),
        snap.width,
        snap.height,
    );
    enc.set_color(png::ColorType::Rgb);
    let data: Vec<u8> = snap
        .pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    enc.write_header().unwrap().write_image_data(&data).unwrap();
}

#[cfg(not(feature = "windows-integration"))]
fn animations_enabled() -> bool {
    std::env::var_os("POSSU_REDUCE_MOTION").is_none()
}
