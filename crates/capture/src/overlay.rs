//! A borderless physical-pixel canvas. The client owns the drawing and edit history.
use crate::model::{Area, Point, pt};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
pub use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{
        ElementState, Ime as Composition, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
    },
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::PhysicalKey,
    platform::run_on_demand::EventLoopExtRunOnDemand,
    window::{CustomCursor, WindowId, WindowLevel},
};
pub use winit::{
    event_loop::EventLoopBuilder,
    keyboard::{KeyCode, ModifiersState},
    window::Window,
};

/// Floating tools have no independent taskbar entry, including after Explorer restarts.
pub(crate) fn floating_attributes() -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    Window::default_attributes().with_skip_taskbar(true)
}

/// A hidden window can acquire a taskbar button when it becomes visible.
pub(crate) fn show_floating(window: &Window) {
    use winit::platform::windows::WindowExtWindows;
    window.set_visible(true);
    window.set_skip_taskbar(true);
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Button {
    Move,
    Down,
    Double,
    Up,
    Right,
    Cancel,
}
pub enum Input {
    Pointer(Button, Point, Option<f32>, u32),
    Key(KeyCode, bool),
    Text(String),
    Preedit(String, Option<usize>),
    Wheel(i32),
    Modifiers(ModifiersState),
    Timeout,
    Shortcut,
}
pub trait Client {
    fn opened(&mut self, window: &Arc<Window>);
    /// Apply all queued samples once. None requests a full presentation.
    fn redraw(&mut self) -> Option<Area>;
    fn needs_redraw(&self) -> bool;
    fn frame(&self) -> &[u32];
    fn input(&mut self, event: Input) -> bool;
    /// Keep the visible surface alive when a modal tool takes over.
    fn handoff(&self) -> bool {
        false
    }
    /// Earliest time after showing the editor that its surface may be reused.
    fn minimum_handoff_age(&self) -> Duration {
        Duration::ZERO
    }
    fn cursor(&self) -> (usize, &'static [u8]);
    fn ime(&self) -> Option<Area>;
    fn warp(&mut self) -> Option<Point>;
    fn deadline(&self) -> Option<Instant>;
    fn focus(&self, _focused: bool) {}
    fn activation_pending(&self) -> bool {
        false
    }
    fn shortcut_pending(&self) -> bool {
        false
    }
}
type Display = softbuffer::Surface<Arc<Window>, Arc<Window>>;
struct Host<'a> {
    client: &'a mut dyn Client,
    bounds: Area,
    display: Option<Display>,
    pending: Vec<WindowEvent>,
    poll: Instant,
    start: Instant,
    mouse: Point,
    touch: Option<u64>,
    click: Option<(Instant, Point)>,
    modifiers: ModifiersState,
    ime: Option<Area>,
    composing: bool,
    cursors: HashMap<usize, CustomCursor>,
    active: Option<usize>,
    error: Option<String>,
}
pub(crate) fn cursor(data: &[u8]) -> Option<winit::window::CustomCursorSource> {
    let (header, png) = data.split_at_checked(4)?;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let image = reader.next_frame(&mut buf).ok()?;
    CustomCursor::from_rgba(
        buf,
        image.width.try_into().ok()?,
        image.height.try_into().ok()?,
        u16::from_le_bytes([header[0], header[1]]),
        u16::from_le_bytes([header[2], header[3]]),
    )
    .ok()
}
impl Host<'_> {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), Box<dyn std::error::Error>> {
        let a = self.bounds;
        let size = PhysicalSize::new(a.w() as u32, a.h() as u32);
        let pos = PhysicalPosition::new(a.l, a.t);
        let attrs = Window::default_attributes()
            .with_title("Possu Capture")
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(pos)
            .with_inner_size(size);
        let w = Arc::new(el.create_window(attrs)?);
        w.set_outer_position(pos);
        let _ = w.request_inner_size(size);
        let ctx = softbuffer::Context::new(w.clone())?;
        let mut display = Display::new(&ctx, w.clone())?;
        display.resize(size.width.try_into()?, size.height.try_into()?)?;
        self.client.opened(&w);
        self.display = Some(display);
        self.present()?;
        self.sync(el);
        self.start = Instant::now();
        w.set_visible(true);
        w.request_redraw();
        w.focus_window();
        Ok(())
    }
    fn present(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let Some(d) = &mut self.display else {
            return Ok(());
        };
        let damage = self.client.redraw();
        let mut buf = d.buffer_mut()?;
        let frame = self.client.frame();
        if buf.len() != frame.len() {
            return Err("invalid screenshot frame".into());
        }
        // Only age one contains the exact previous frame. Other swapchains,
        // new windows and expose events require a complete refresh.
        let w = self.bounds.w();
        if let Some(a) = damage
            && buf.age() == 1
            && a.l >= 0
            && a.t >= 0
            && a.r <= w
            && a.b <= self.bounds.h()
            && a.w() > 0
            && a.h() > 0
        {
            for y in a.t..a.b {
                let row = (y * w + a.l) as usize..(y * w + a.r) as usize;
                for (p, c) in buf[row.clone()].iter_mut().zip(&frame[row]) {
                    *p = c & 0xffffff;
                }
            }
            buf.present_with_damage(&[softbuffer::Rect {
                x: a.l as u32,
                y: a.t as u32,
                width: (a.w() as u32).try_into()?,
                height: (a.h() as u32).try_into()?,
            }])?;
            return Ok(());
        }
        for (p, c) in buf.iter_mut().zip(frame) {
            *p = c & 0xffffff;
        }
        buf.present()?;
        Ok(())
    }
    fn sync(&mut self, el: &ActiveEventLoop) {
        let Some(d) = &self.display else { return };
        let w = d.window();
        let ime = self.client.ime();
        if ime != self.ime {
            if ime.is_some() != self.ime.is_some() {
                w.set_ime_allowed(ime.is_some());
                self.composing = false;
            }
            if let Some(a) = ime {
                w.set_ime_cursor_area(
                    PhysicalPosition::new(a.l, a.t),
                    PhysicalSize::new(a.w() as u32, a.h() as u32),
                );
            }
            self.ime = ime;
        }
        if let Some(p) = self.client.warp() {
            let _ = w.set_cursor_position(PhysicalPosition::new(p.x, p.y));
        }
        let (id, data) = self.client.cursor();
        if self.active != Some(id) {
            if let Some(c) = self.cursors.get(&id) {
                w.set_cursor(c.clone());
            } else if let Some(src) = cursor(data) {
                let c = el.create_custom_cursor(src);
                w.set_cursor(c.clone());
                self.cursors.insert(id, c);
            }
            self.active = Some(id);
        }
        if self.client.needs_redraw() {
            w.request_redraw();
        }
    }
    fn send(&mut self, el: &ActiveEventLoop, event: Input) {
        if self.client.handoff() {
            return;
        }
        if self.client.input(event) {
            self.sync(el)
        } else if self.client.handoff() {
            el.set_control_flow(ControlFlow::Poll);
        } else {
            el.exit()
        }
    }
    fn pointer(&mut self, el: &ActiveEventLoop, mut button: Button, force: Option<f32>) {
        let pos = self.mouse;
        if button == Button::Down {
            if self.click.take().is_some_and(|(t, p)| {
                t.elapsed() < Duration::from_millis(500)
                    && p.x.abs_diff(pos.x) <= 4
                    && p.y.abs_diff(pos.y) <= 4
            }) {
                button = Button::Double;
            } else {
                self.click = Some((Instant::now(), pos));
            }
        }
        self.send(
            el,
            Input::Pointer(button, pos, force, self.start.elapsed().as_millis() as u32),
        );
    }
}
impl ApplicationHandler for Host<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.display.is_none()
            && let Err(err) = self.open(el)
        {
            self.error = Some(err.to_string());
            el.exit();
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Some backends queue destruction. Hide the old client before another
        // modal tool starts, even if its event loop has not resumed yet.
        if let Some(surface) = self.display.take() {
            surface.window().set_visible(false);
            surface.window().set_title("");
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if el.exiting() || self.client.handoff() {
            return;
        }
        if Instant::now() >= self.poll {
            self.poll = Instant::now() + Duration::from_millis(80);
            if self.client.activation_pending()
                && let Some(display) = &self.display
            {
                display.window().focus_window();
            }
            if self.client.shortcut_pending() {
                self.send(el, Input::Shortcut);
            }
        }
        if self.client.deadline().is_some_and(|t| Instant::now() >= t) {
            self.send(el, Input::Timeout);
        }
        el.set_control_flow(
            self.client
                .deadline()
                .map_or(ControlFlow::WaitUntil(self.poll), |t| {
                    ControlFlow::WaitUntil(self.poll.min(t))
                }),
        );
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if el.exiting() || self.display.as_ref().is_none_or(|d| d.window().id() != id) {
            return;
        }
        use ElementState::Pressed;
        use WindowEvent::*;
        match event {
            CloseRequested | Destroyed => el.exit(),
            // Escape or a button release may follow the click in this pump.
            _ if self.client.handoff() => self.pending.push(event),
            ScaleFactorChanged {
                mut inner_size_writer,
                ..
            } => {
                let _ = inner_size_writer.request_inner_size(PhysicalSize::new(
                    self.bounds.w() as u32,
                    self.bounds.h() as u32,
                ));
            }
            RedrawRequested => {
                if let Err(err) = self.present() {
                    self.error = Some(err.to_string());
                    el.exit();
                }
            }
            Focused(true) => self.client.focus(true),
            Focused(false) => {
                self.client.focus(false);
                self.touch = None;
                self.click = None;
                self.modifiers = ModifiersState::empty();
                self.composing = false;
                self.pointer(el, Button::Cancel, None);
            }
            ModifiersChanged(m) => {
                self.modifiers = m.state();
                self.send(el, Input::Modifiers(self.modifiers));
            }
            WindowEvent::Ime(i) if self.ime.is_some() => match i {
                Composition::Commit(text) => {
                    self.composing = false;
                    self.send(el, Input::Text(text));
                }
                Composition::Preedit(text, range) => {
                    self.composing = !text.is_empty();
                    self.send(el, Input::Preedit(text, range.map(|p| p.0)));
                }
                Composition::Disabled => {
                    self.composing = false;
                    self.send(el, Input::Preedit(String::new(), None));
                }
                Composition::Enabled => {}
            },
            KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == Pressed && !self.composing => {
                let text = event.text.filter(|s| {
                    self.ime.is_some()
                        && !self.modifiers.control_key()
                        && s.chars().any(|c| !c.is_control())
                });
                if let Some(s) = text {
                    self.send(el, Input::Text(s.to_string()));
                } else if let PhysicalKey::Code(k) = event.physical_key {
                    self.send(el, Input::Key(k, event.repeat));
                }
            }
            CursorMoved { position, .. } if self.touch.is_none() => {
                self.mouse = pt(position.x as i32, position.y as i32);
                self.pointer(el, Button::Move, None);
            }
            MouseInput { state, button, .. } if self.touch.is_none() => {
                let b = match (button, state) {
                    (MouseButton::Left, Pressed) => Button::Down,
                    (MouseButton::Left, _) => Button::Up,
                    (MouseButton::Right, ElementState::Released) => Button::Right,
                    _ => return,
                };
                self.pointer(el, b, None);
            }
            MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if y != 0. {
                    self.send(el, Input::Wheel(y.signum() as i32));
                }
            }
            Touch(t) => {
                let b = match t.phase {
                    TouchPhase::Started if self.touch.is_none() => {
                        self.touch = Some(t.id);
                        Button::Down
                    }
                    _ if self.touch != Some(t.id) => return,
                    TouchPhase::Moved => Button::Move,
                    TouchPhase::Ended => {
                        self.touch = None;
                        Button::Up
                    }
                    TouchPhase::Cancelled => {
                        self.touch = None;
                        Button::Cancel
                    }
                    _ => return,
                };
                self.mouse = pt(t.location.x as i32, t.location.y as i32);
                self.pointer(
                    el,
                    b,
                    t.force
                        .map(|f| f.normalized() as f32)
                        .filter(|x| *x > 0.)
                        .map(|x| x.min(1.)),
                );
            }
            _ => {}
        }
    }
}
thread_local! {static EVENT_LOOP:RefCell<Option<EventLoop<()>>>=const{RefCell::new(None)};}
/// Initialize winit's display scaling before measuring or capturing the desktop.
/// Leave the first event dispatch to the window owner.
pub fn initialize(configure: impl FnOnce(&mut EventLoopBuilder<()>)) -> Result<(), String> {
    with_loop(configure, |_| Ok(()))
}

pub fn run(
    client: &mut dyn Client,
    bounds: Area,
    mouse: Point,
    configure: impl FnOnce(&mut EventLoopBuilder<()>),
) -> Result<Option<crate::modal::Modal>, String> {
    use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
    let mut host = Host {
        client,
        bounds,
        mouse,
        display: None,
        pending: Vec::new(),
        poll: Instant::now(),
        start: Instant::now(),
        touch: None,
        click: None,
        modifiers: ModifiersState::empty(),
        ime: None,
        composing: false,
        cursors: HashMap::new(),
        active: None,
        error: None,
    };

    // A live window must stay on the same running event loop. Pump until
    // either the editor exits normally or a modal tool takes over its surface.
    with_loop(configure, |events| {
        loop {
            match events.pump_app_events(None, &mut host) {
                PumpStatus::Exit(_) => return host.error.take().map_or(Ok(None), Err),
                PumpStatus::Continue if host.client.handoff() => {
                    let ready = host.start + host.client.minimum_handoff_age();
                    if Instant::now() < ready {
                        events.set_control_flow(ControlFlow::WaitUntil(ready));
                        continue;
                    }
                    events.set_control_flow(ControlFlow::Wait);
                    let surface = host.display.take().ok_or("截图窗口已关闭")?;
                    surface.window().set_ime_allowed(false);
                    let mut modal = crate::modal::Modal::from_surface(
                        crate::modal::Role::Capture,
                        bounds,
                        surface,
                        host.mouse,
                    );
                    modal.resume_input(
                        std::mem::take(&mut host.cursors),
                        host.modifiers.control_key(),
                        host.pending.drain(..),
                    );
                    return Ok(Some(modal));
                }
                PumpStatus::Continue => {}
            }
        }
    })
}
pub(crate) fn run_app(
    host: &mut impl ApplicationHandler,
    configure: impl FnOnce(&mut EventLoopBuilder<()>),
) -> Result<(), String> {
    with_loop(configure, |events| {
        events.run_app_on_demand(host).map_err(|e| e.to_string())
    })
}
pub(crate) fn with_loop<T>(
    configure: impl FnOnce(&mut EventLoopBuilder<()>),
    run: impl FnOnce(&mut EventLoop<()>) -> Result<T, String>,
) -> Result<T, String> {
    EVENT_LOOP.with_borrow_mut(|slot| {
        if slot.is_none() {
            let mut builder = EventLoop::builder();
            configure(&mut builder);
            *slot = Some(builder.build().map_err(|e| e.to_string())?);
        }
        run(slot.as_mut().unwrap())
    })
}
