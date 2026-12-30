//! Modal screen tools share the editor's event loop. A confirmation consumes
//! the same input queue as its parent, without starting a nested event loop.
use crate::{
    model::{Area, Point, pt},
    overlay,
    raster::Canvas,
    window::{Event, Key},
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
pub use winit::window::Icon;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopBuilder},
    keyboard::{KeyCode, PhysicalKey},
    platform::pump_events::{EventLoopExtPumpEvents, PumpStatus},
    window::{CustomCursor, Window, WindowId, WindowLevel},
};
#[derive(Clone, Copy, PartialEq)]
pub enum Role {
    Capture,
    Controls,
    Border,
    Preview,
}

fn key(code: KeyCode) -> Option<Key> {
    use KeyCode::*;
    Some(match code {
        Escape => Key::Escape,
        Tab => Key::Tab,
        Enter | NumpadEnter => Key::Enter,
        Space => Key::Space,
        F3 => Key::F3,
        KeyC => Key::C,
        KeyT => Key::T,
        KeyS => Key::S,
        KeyR => Key::R,
        ArrowUp => Key::Up,
        ArrowDown => Key::Down,
        ArrowLeft => Key::Left,
        ArrowRight => Key::Right,
        PageUp => Key::PageUp,
        PageDown => Key::PageDown,
        Home => Key::Home,
        End => Key::End,
        Delete => Key::Delete,
        BracketLeft => Key::LeftBracket,
        BracketRight => Key::RightBracket,
        _ => return None,
    })
}

struct Input {
    id: WindowId,
    events: VecDeque<Event>,
    mouse: Point,
    ctrl: bool,
    bounds: Area,
}
impl Input {
    fn push(&mut self, event: Event) {
        if matches!(
            (self.events.back(), event),
            (Some(Event::Move(_)), Event::Move(_)) | (Some(Event::Paint), Event::Paint)
        ) {
            self.events.pop_back();
        }
        self.events.push_back(event);
    }
}
impl ApplicationHandler for Input {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id == self.id {
            self.receive(event);
        }
    }
}
impl Input {
    fn receive(&mut self, event: WindowEvent) {
        use WindowEvent::*;
        let ev = match event {
            CloseRequested | Destroyed => Event::Close,
            RedrawRequested => Event::Paint,
            ScaleFactorChanged { .. } => Event::DisplayChanged,
            Resized(s)
                if s.width > 0
                    && s.height > 0
                    && (s.width as i32, s.height as i32) != (self.bounds.w(), self.bounds.h()) =>
            {
                Event::DisplayChanged
            }
            Focused(false) => {
                self.ctrl = false;
                Event::Release
            }
            ModifiersChanged(m) => {
                self.ctrl = m.state().control_key();
                return;
            }
            KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let Some(key) = key(code) else { return };
                Event::Key {
                    key,
                    ctrl: self.ctrl,
                    repeat: event.repeat,
                }
            }
            CursorMoved { position, .. } => {
                self.mouse = pt(position.x as i32, position.y as i32);
                Event::Move(self.mouse)
            }
            MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state == ElementState::Pressed {
                    Event::Press(self.mouse)
                } else {
                    Event::Release
                }
            }
            MouseInput {
                button: MouseButton::Right,
                state: ElementState::Released,
                ..
            } => Event::Cancel,
            MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y * 120.).round() as i16,
                    MouseScrollDelta::PixelDelta(p) => p.y.round() as i16,
                };
                if delta == 0 {
                    return;
                }
                Event::Wheel {
                    screen: pt(self.bounds.l + self.mouse.x, self.bounds.t + self.mouse.y),
                    delta,
                }
            }
            _ => return,
        };
        self.push(ev)
    }
}

// Window creation and custom cursors require an active loop. Keep these
// operations synchronous so callers can finish setup before showing a window.
struct Once<F>(Option<F>);
impl<F: FnOnce(&ActiveEventLoop)> ApplicationHandler for Once<F> {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn new_events(&mut self, el: &ActiveEventLoop, _: StartCause) {
        if let Some(f) = self.0.take() {
            f(el)
        }
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}
fn active<T>(
    configure: impl FnOnce(&mut EventLoopBuilder<()>),
    f: impl FnOnce(&ActiveEventLoop) -> T,
) -> Option<T> {
    overlay::with_loop(configure, |el| {
        let mut result = None;
        let mut once = Once(Some(|el: &ActiveEventLoop| {
            el.set_control_flow(ControlFlow::Wait);
            result = Some(f(el))
        }));
        el.pump_app_events(Some(Duration::ZERO), &mut once);
        Ok(result)
    })
    .ok()
    .flatten()
}

thread_local! {static WINDOWS:Cell<usize>=const{Cell::new(0)};}
type Layout = Vec<(i32, i32, u32, u32)>;
fn layout(window: &Window) -> Layout {
    let mut monitors = window
        .available_monitors()
        .map(|m| {
            let p = m.position();
            let s = m.size();
            (p.x, p.y, s.width, s.height)
        })
        .collect::<Vec<_>>();
    monitors.sort_unstable();
    monitors
}
pub struct Modal {
    surface: RefCell<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    window: Arc<Window>,
    role: Role,
    monitors: Layout,
    check_at: Cell<Instant>,
    input: RefCell<Input>,
    timer: Rc<Cell<Option<Tick>>>,
    failed: Cell<bool>,
    cursors: RefCell<HashMap<usize, CustomCursor>>,
}
impl Drop for Modal {
    fn drop(&mut self) {
        self.window.set_visible(false);
        WINDOWS.with(|count| {
            count.set(count.get() - 1);
            if count.get() == 0 {
                // Reset the runner so the next editor receives Resumed.
                active(|_| {}, |el| el.exit());
            }
        });
    }
}

struct Frame<'a>(&'a mut [u32], (i32, i32));
impl Canvas for Frame<'_> {
    fn dimensions(&self) -> (i32, i32) {
        self.1
    }
    fn pixels(&mut self) -> &mut [u32] {
        self.0
    }
}
impl Modal {
    pub fn create(
        role: Role,
        a: Area,
        icons: Option<(Icon, Icon)>,
        configure: impl FnOnce(&mut EventLoopBuilder<()>),
    ) -> Option<Self> {
        if a.l >= a.r || a.t >= a.b {
            return None;
        }
        let size = PhysicalSize::new(a.w() as u32, a.h() as u32);
        let pos = PhysicalPosition::new(a.l, a.t);
        let title = match role {
            Role::Capture => "Possu Capture",
            Role::Controls | Role::Border => "Possu 录屏",
            Role::Preview => "Possu 录屏历史与预览",
        };
        let attrs = if role == Role::Preview {
            use winit::platform::windows::WindowAttributesExtWindows;
            let (small, big) = icons?;
            Window::default_attributes()
                .with_window_icon(Some(small))
                .with_taskbar_icon(Some(big))
        } else {
            overlay::floating_attributes().with_window_level(WindowLevel::AlwaysOnTop)
        };
        let attrs = attrs
            .with_title(title)
            .with_visible(false)
            .with_active(role != Role::Border)
            .with_decorations(false)
            .with_resizable(false)
            .with_position(pos)
            .with_inner_size(size);
        let window = Arc::new(active(configure, |el| el.create_window(attrs))?.ok()?);
        window.set_outer_position(pos);
        let _ = window.request_inner_size(size);
        if role == Role::Border {
            window.set_cursor_hittest(false).ok()?;
        }
        let context = softbuffer::Context::new(window.clone()).ok()?;
        let mut surface = softbuffer::Surface::new(&context, window.clone()).ok()?;
        surface
            .resize(size.width.try_into().ok()?, size.height.try_into().ok()?)
            .ok()?;
        Some(Self::from_surface(role, a, surface, pt(0, 0)))
    }
    pub(crate) fn from_surface(
        role: Role,
        a: Area,
        surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
        mouse: Point,
    ) -> Self {
        let window = surface.window().clone();
        let input = Input {
            id: window.id(),
            events: VecDeque::new(),
            mouse,
            bounds: a,
            ctrl: false,
        };
        WINDOWS.with(|count| count.set(count.get() + 1));
        Self {
            monitors: layout(&window),
            check_at: Cell::new(Instant::now() + Duration::from_secs(1)),
            surface: RefCell::new(surface),
            window,
            role,
            input: RefCell::new(input),
            timer: Rc::default(),
            failed: Cell::new(false),
            cursors: RefCell::new(HashMap::new()),
        }
    }
    pub(crate) fn resume_input(
        &mut self,
        cursors: HashMap<usize, CustomCursor>,
        ctrl: bool,
        events: impl Iterator<Item = WindowEvent>,
    ) {
        *self.cursors.get_mut() = cursors;
        let input = self.input.get_mut();
        input.ctrl = ctrl;
        for event in events {
            input.receive(event);
        }
    }
    pub fn window(&self) -> &Window {
        &self.window
    }
    pub fn show(&self) {
        if self.role == Role::Preview {
            self.window.set_visible(true)
        } else {
            overlay::show_floating(&self.window)
        }
        if self.role != Role::Border {
            self.window.focus_window();
        }
    }
    /// Rebind the drawing surface after enabling click-through. The previous
    /// backing store belongs to the editor's non-layered window.
    pub fn into_border(mut self, controls: &Self) -> Option<Self> {
        self.window.set_cursor_hittest(false).ok()?;
        {
            use winit::platform::windows::WindowExtWindows;
            self.window.set_skip_taskbar(true);
        }
        let size = self.window.inner_size();
        let context = softbuffer::Context::new(self.window.clone()).ok()?;
        let mut surface = softbuffer::Surface::new(&context, self.window.clone()).ok()?;
        surface
            .resize(size.width.try_into().ok()?, size.height.try_into().ok()?)
            .ok()?;
        self.surface.replace(surface);
        // Only keyboard commands and close belong to the new control bar.
        // In particular the editor's button release has different coordinates.
        controls
            .input
            .borrow_mut()
            .events
            .extend(self.input.get_mut().events.drain(..).filter(|event| {
                matches!(
                    event,
                    Event::Key { .. } | Event::Close | Event::DisplayChanged
                )
            }));
        self.role = Role::Border;
        Some(self)
    }
    /// Present only the ring. Never blit the editor's full desktop during a pulse.
    pub fn fill_border(&self, color: u32, strips: &[Area]) -> bool {
        let mut surface = self.surface.borrow_mut();
        let Ok(mut buf) = surface.buffer_mut() else {
            return false;
        };
        if strips.is_empty() {
            buf.fill(color);
            return buf.present().is_ok();
        }
        let width = buf.width().get() as usize;
        let mut damage = Vec::with_capacity(strips.len());
        for &a in strips {
            if a.l < 0
                || a.t < 0
                || a.r <= a.l
                || a.b <= a.t
                || a.r as usize > width
                || a.b as u32 > buf.height().get()
            {
                return false;
            }
            for y in a.t..a.b {
                let row = y as usize * width;
                buf[row + a.l as usize..row + a.r as usize].fill(color);
            }
            damage.push(softbuffer::Rect {
                x: a.l as u32,
                y: a.t as u32,
                width: (a.w() as u32).try_into().unwrap(),
                height: (a.h() as u32).try_into().unwrap(),
            });
        }
        buf.present_with_damage(&damage).is_ok()
    }
    pub fn present(&self, pixels: &[u32], size: (i32, i32)) {
        let mut surface = self.surface.borrow_mut();
        let mut buf = match surface.buffer_mut() {
            Ok(b) => b,
            Err(_) => {
                self.failed.set(true);
                return;
            }
        };
        let a = self.input.borrow().bounds;
        if size == (a.w(), a.h()) {
            buf.copy_from_slice(pixels)
        } else {
            let rect = crate::properties::area(0, 0, a.w(), a.h());
            crate::scale::fit(
                pixels,
                size,
                &mut Frame(&mut buf, (a.w(), a.h())),
                rect,
                rect,
            );
        }
        if buf.present().is_err() {
            self.failed.set(true)
        }
    }
    pub fn cursor(&self, (id, data): (usize, &[u8])) {
        let mut cursors = self.cursors.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(entry) = cursors.entry(id) {
            let Some(source) = overlay::cursor(data) else {
                return;
            };
            let Ok(c) = overlay::with_loop(|_| {}, |el| Ok(el.create_custom_cursor(source))) else {
                return;
            };
            entry.insert(c);
        }
        self.window.set_cursor(cursors[&id].clone());
    }
    pub fn timer(&self, id: usize, ms: u64) -> Timer {
        let interval = Duration::from_millis(ms);
        let prev = self
            .timer
            .replace(Some((id, interval, Instant::now() + interval)));
        Timer(self.timer.clone(), prev)
    }
    pub fn event(&self) -> Option<Event> {
        let mut input = self.input.borrow_mut();
        loop {
            if self.failed.get() {
                return None;
            }
            if let Some(e) = input.events.pop_front() {
                return Some(e);
            }
            // A frame may take longer than the timer period. Pump even on
            // overdue ticks so a slow encoder cannot starve Stop or Escape.
            let mut wake = self.timer.get().map(|(_, _, next)| next);
            if self.role != Role::Preview {
                let check = self.check_at.get();
                wake = Some(wake.map_or(check, |next| next.min(check)));
            }
            let timeout = wake.map(|at| at.saturating_duration_since(Instant::now()));
            let status =
                overlay::with_loop(|_| {}, |el| Ok(el.pump_app_events(timeout, &mut *input)))
                    .ok()?;
            if matches!(status, PumpStatus::Exit(_)) {
                return None;
            }
            let now = Instant::now();
            if self.role != Role::Preview && now >= self.check_at.get() {
                self.check_at.set(now + Duration::from_secs(1));
                if layout(&self.window) != self.monitors {
                    return Some(Event::DisplayChanged);
                }
            }
            if let Some((id, d, next)) = self.timer.get()
                && now >= next
            {
                self.timer.set(Some((id, d, now + d)));
                input.push(Event::Timer(id));
            }
        }
    }
}
type Tick = (usize, Duration, Instant);
pub struct Timer(Rc<Cell<Option<Tick>>>, Option<Tick>);
impl Drop for Timer {
    fn drop(&mut self) {
        self.0.set(self.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_modal_shortcuts() {
        for (input, expected) in [
            (KeyCode::NumpadEnter, Key::Enter),
            (KeyCode::Enter, Key::Enter),
            (KeyCode::ArrowUp, Key::Up),
            (KeyCode::ArrowDown, Key::Down),
            (KeyCode::BracketLeft, Key::LeftBracket),
            (KeyCode::BracketRight, Key::RightBracket),
            (KeyCode::Delete, Key::Delete),
            (KeyCode::Escape, Key::Escape),
            (KeyCode::KeyR, Key::R),
            (KeyCode::KeyC, Key::C),
            (KeyCode::KeyS, Key::S),
            (KeyCode::KeyT, Key::T),
            (KeyCode::F3, Key::F3),
        ] {
            assert_eq!(key(input), Some(expected));
        }
        assert_eq!(key(KeyCode::Numpad8), None);
    }
}
