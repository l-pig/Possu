//! CPUI event loop bridge. Workers send data and wake the UI without polling.
use super::*;
use cpui::{AppControl, Window};
use possu_platform::popup::{self, Notification, Popup, RecordingInput, animations_enabled};
use std::sync::{Arc, OnceLock, mpsc};
type Task = Box<dyn FnOnce(&mut Launcher, &mut Tx) + Send>;
pub(super) enum Event {
    Update(Task),
    Show,
    Blur,
    Recompose,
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
    let logo = popup::logo_down();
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
    pub targets: std::collections::HashMap<String, (f32, f32)>,
    pub focus: Option<String>,
    pub scroll: Option<String>,
    size: Option<(f32, f32)>,
    tasks: Vec<Task>,
    popup: Popup,
    pub block_text: bool,
    repeat: bool,
}
impl Tx {
    pub fn window_visible(&self) -> bool {
        self.popup.visible()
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
    pub fn copy_then(
        &mut self,
        text: String,
        then: impl FnOnce(&mut Launcher, std::io::Result<()>, &mut Tx) + Send + 'static,
    ) {
        self.tasks.push(Box::new(move |s, tx| {
            let result = possu_platform::clipboard::copy(&text);
            then(s, result, tx);
        }))
    }
    fn pick(
        &mut self,
        folder: bool,
        then: impl FnOnce(&mut Launcher, possu_platform::Result<Option<PathBuf>>, &mut Tx)
        + Send
        + 'static,
    ) {
        self.tasks
            .push(Box::new(move |s, tx| then(s, tx.popup.choose(folder), tx)));
    }
    pub fn open_folder(
        &mut self,
        then: impl FnOnce(&mut Launcher, possu_platform::Result<Option<PathBuf>>, &mut Tx)
        + Send
        + 'static,
    ) {
        self.pick(true, then)
    }
    pub fn open_file(
        &mut self,
        then: impl FnOnce(&mut Launcher, possu_platform::Result<Option<PathBuf>>, &mut Tx)
        + Send
        + 'static,
    ) {
        self.pick(false, then)
    }
}

impl Tx {
    pub fn begin_drag(&self) {
        self.popup.begin_drag()
    }
}
impl AppHandle {
    fn notification(&self, event: Notification) {
        match event {
            Notification::Blur => self.send(Event::Blur),
            Notification::Recompose => self.send(Event::Recompose),
            Notification::Record(index, event) => self.update(move |s, tx| {
                if s.settings == Some(2) && s.recording == Some(index) {
                    match event {
                        RecordingInput::CtrlAlt => {
                            s.settings_error = "按住 Ctrl + Alt，再按字母、数字或功能键，Esc 取消"
                        }
                        RecordingInput::Chord(key) => {
                            let key = KeyEvent {
                                key: match key.key {
                                    popup::Key::Text(t) => Key::Text(t),
                                    popup::Key::Enter => Key::Enter,
                                    popup::Key::Function(n) => Key::Function(n),
                                    popup::Key::Tab => Key::Tab,
                                },
                                mods: cpui::Mods {
                                    ctrl: true,
                                    alt: true,
                                    shift: key.shift,
                                    cmd: false,
                                },
                                logo: key.logo,
                            };
                            s.settings_key(&key, tx);
                        }
                    }
                }
            }),
        }
    }
}
struct HeightChange {
    start: std::time::Instant,
    from: i32,
    to: i32,
}
struct Host {
    resize: Option<HeightChange>,
    animations: bool,
    motion: motion::Motion,
    state: Launcher,
    rx: mpsc::Receiver<Event>,
    tx: Tx,
    system_corners: bool,
    region: Option<(i32, i32, i32)>,
    popup_hook: bool,
    focused: bool,
}
impl Launcher {
    fn hide_on_blur(&self) -> bool {
        self.settings.is_none()
            && self.prefs.hide_blur
            && self.can_hide()
            && !popup::capture_focused()
    }
}
impl Host {
    // Advance before painting. Resizing on every completed paint would discard
    // each freshly rendered layered window buffer until the last frame.
    fn advance_size(&mut self) {
        let Some(change) = &self.resize else {
            return;
        };
        let ms = change.start.elapsed().as_secs_f32() * 1000.;
        let done = ms >= 150. || !self.animations || !self.tx.window_visible();
        let f = if done {
            1.
        } else {
            cpui::Easing::CubicBezier(0.22, 1., 0.36, 1.).at(ms / 150.)
        };
        let h = change.from + ((change.to - change.from) as f32 * f).round() as i32;
        if done {
            self.resize = None;
        }
        self.tx.popup.set_height(h);
    }
    fn flush(&mut self) {
        for task in std::mem::take(&mut self.tx.tasks) {
            task(&mut self.state, &mut self.tx)
        }
        self.tx.popup.recording(
            self.state
                .recording
                .filter(|_| self.state.settings == Some(2)),
        );

        if self.tx.popup.attached()
            && let Some((w, h)) = self.tx.size.take()
            && let Some(bounds) = self.tx.popup.bounds()
        {
            let (w, h) = (
                (w * bounds.scale).round() as i32,
                (h * bounds.scale).round() as i32,
            );
            let old_h = bounds.height;
            if self.resize.as_ref().is_some_and(|anim| anim.to == h) && bounds.width == w {
                return;
            }
            self.resize = None;
            if (bounds.width, old_h) == (w, h) {
                return;
            }
            if old_h != h && self.animations && self.focused && self.tx.window_visible() {
                self.resize = Some(HeightChange {
                    start: std::time::Instant::now(),
                    from: old_h,
                    to: h,
                });
            }
            self.tx
                .popup
                .place(&bounds, w, if self.resize.is_some() { old_h } else { h }, h);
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
        self.state.handle.wake.get_or_init(|| app.waker());
        let s = &mut self.state;
        for action in integration::actions(s.keys.as_ref(), &s.bindings, s.tray.as_ref()) {
            s.desktop_action(action, &mut self.tx);
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Update(f) => f(&mut self.state, &mut self.tx),
                Event::Show => {
                    self.animations = animations_enabled();
                    app.show_window(Window::MAIN);
                    app.focus_window(Window::MAIN);
                    let target = if self.state.settings.is_some() {
                        "preferences"
                    } else {
                        "search"
                    };
                    self.tx.focus(target, false);
                }
                Event::Recompose => {
                    self.animations = animations_enabled();
                }
                Event::Blur => {
                    if self.tx.window_visible()
                        && !self.tx.popup.focused()
                        && self.state.hide_on_blur()
                    {
                        self.state.clear_clips();
                        self.state.hide();
                    }
                }
                Event::Hide => {
                    self.motion = Default::default();
                    self.tx.popup.end_drag();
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
        self.advance_size();
    }
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        if !self.tx.popup.attached()
            && (!crate::visual() || std::env::var_os("POSSU_LIVE_FIXTURE").is_some())
        {
            let handle = self.state.handle.clone();
            self.popup_hook = self
                .tx
                .popup
                .attach(ui, move |event| handle.notification(event));
            if self.tx.popup.attached() {
                self.system_corners = self.tx.popup.round_corners();
            }
        }
        let sys = ui.theme().is_dark();
        let s = &mut self.state;
        let tx = &mut self.tx;
        s.handle.wake.get_or_init(|| ui.waker());
        if !s.mounted && !crate::visual() {
            s.mount(tx);
        }
        let focused = tx.popup.focused();
        if !self.popup_hook && self.focused && !focused && s.hide_on_blur() {
            s.clear_clips();
            s.hide();
        }
        self.focused = focused;
        if tx.popup.attached() && !self.system_corners {
            tx.popup
                .sync_region(ui::WINDOW_RADIUS, &mut self.region, crate::visual());
        }
        tx.block_text = false;
        if !popup::enter_down() {
            tx.repeat = false;
        }
        for short in ui.input().shortcuts.clone() {
            if let Some(e) = convert(short) {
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
        self.motion.update(s, ui, self.animations);
        let dark = match s.prefs.theme {
            1 => true,
            2 => sys,
            _ => false,
        };
        let root = ui::view(s, dark, self.system_corners, &mut self.motion);
        if s.settings.is_some() && self.motion.settings.needs_frame() {
            ui.request_repaint();
        }
        ui.set_text_antialias(if s.settings.is_none() && !s.clips.active {
            cpui::TextAntialias::Grayscale
        } else {
            cpui::TextAntialias::System
        });
        let mut theme = ui::native_theme(dark);
        if !self.animations {
            theme.motion = 0.;
        }
        if self.motion.fast() {
            theme.motion_effects.scroll = false;
        }
        ui.with_theme(theme, |ui| root.draw(ui, s, tx, false));
        // A layered frame built at the old size cannot be presented after SetWindowPos.
        if !tx.tasks.is_empty() || tx.size.is_some() || self.resize.is_some() {
            ui.request_repaint();
        }
        self.flush();
        // A repaint alone only invokes ui(). Wake the update hook so the next
        // client size is committed before CPUI allocates its paint buffer.
        if self.resize.is_some() {
            ui.waker().wake();
        }
    }
}
pub(super) fn fonts() -> cpui::FontSet {
    // Use the same embedded family for all native pages, including input fields.
    // CPUI resolves sibling weights from the supplied bytes, without installing fonts.
    let mut fonts = cpui::FontSet::default();
    use possu_core::brand::{HARMONY_BOLD, HARMONY_MEDIUM, HARMONY_REGULAR};
    fonts.ui = [HARMONY_REGULAR, HARMONY_MEDIUM, HARMONY_BOLD]
        .into_iter()
        .map(cpui::FontSpec::Bytes)
        .collect();
    fonts.mono = fonts.ui.clone();
    fonts
}
pub(super) fn run(state: Launcher, rx: mpsc::Receiver<Event>) {
    let size = (680., 516.);
    #[cfg(feature = "visual-test")]
    let size = if crate::visual() {
        fixtures::size()
    } else {
        size
    };
    let fonts = fonts();
    let options = cpui::Options::new("Possu")
        .fonts(fonts)
        .size(size.0, size.1)
        .centered()
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .icon(integration::icon());
    let app = Host {
        resize: None,
        animations: animations_enabled(),
        motion: Default::default(),
        state,
        rx,
        tx: Tx::default(),
        system_corners: false,
        region: None,
        popup_hook: false,
        focused: false,
    };
    #[cfg(feature = "visual-test")]
    if crate::visual() {
        if std::env::var_os("POSSU_LIVE_FIXTURE").is_none() {
            return capture(app, size, &options.fonts);
        }
        // Bound the lifetime of the foreground fixture without touching other instances.
        let handle = app.state.handle.clone();
        std::thread::spawn(move || {
            let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
            if std::env::var("POSSU_LIVE_FIXTURE").as_deref() == Ok("page-motion") {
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
                        let b = tx.popup.bounds().unwrap();
                        let scale = b.scale;
                        let (w, h) = s.page_size();
                        assert_eq!(
                            (b.width, b.height),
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
                        tx.popup.simulate_ctrl_alt(letter);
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
                handle.show();
                pause(1000);

                handle.update(|s, tx| {
                    s.prefs.hide_blur = true;
                    tx.popup.test_drag();
                });
                pause(1200);
                handle.update(|_, tx| tx.popup.blur());
                pause(1200);
                handle.update(|s, tx| {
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
                    s.desktop_action(integration::Action::Screenshot, tx);
                    assert_eq!(s.notice, "fixture-capture");
                    s.notice = "";
                    tx.popup.focus_capture_fixture();
                });
                pause(700);
                handle.update(|s, tx| {
                    assert!(tx.window_visible());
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
                    s.desktop_action(integration::Action::Screenshot, tx);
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
    // Shell dialogs and the Windows clipboard require an STA on the UI thread.
    let _apartment = possu_platform::Apartment::init();
    if let Err(e) = cpui::run(options, app) {
        eprintln!("CPUI: {e}");
    }
}

#[cfg(feature = "visual-test")]
fn capture(mut app: Host, size: (f32, f32), fonts: &cpui::FontSet) {
    let arg = |flag: &str| std::env::args_os().skip_while(|a| a != flag).nth(1);
    let mut ctx = cpui::Context::new(ui::native_theme(false));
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
                "check-clip" => {
                    let pos = e["index"].as_u64().unwrap() as usize;
                    assert!(app.state.clips.active);
                    assert_eq!(app.state.clips.motion_state().1, pos);
                    assert_eq!(
                        app.state.clips.current(),
                        e["item"].as_u64().map(|i| i as usize)
                    );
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
