#![allow(unsafe_op_in_unsafe_fn)]
use possu_capture::model::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
mod cursor;
mod record;
mod ruler;
mod scroll;
const RECORD_BUTTON: usize = SCROLL_BUTTON + 1;
const UNDO_BUTTON: usize = RECORD_BUTTON + 1;
const REDO_BUTTON: usize = UNDO_BUTTON + 1;
const SCROLL_BUTTON: usize = RULER_BUTTON + 1;
mod sampler;
use ruler::Ruler;
const RULER_BUTTON: usize = SAMPLER_BUTTON + 1;
use sampler::Sampler;
const SAMPLER_BUTTON: usize = TOOLS.len() + 1;
const SAMPLE_TIMER: usize = 88;
mod properties;
mod text;
use properties::Field;
mod surface;
use surface::Surface;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
mod draw;
use draw::{area, bars};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Undo,
    Redo,
    Pin,
    Save,
    Cancel,
    Copy,
    Color,
    CopySample,
    CopyDistance,
    Scroll,
    Record,
}
const ACTIONS: [Action; 6] = [
    Action::Undo,
    Action::Redo,
    Action::Pin,
    Action::Save,
    Action::Cancel,
    Action::Copy,
];

use possu_capture::editor::{Drag, PointerAction, State};
struct Editor {
    pointer: Option<cursor::Snapshot>,
    show_pointer: bool,
    ruler: Option<Ruler>,
    sampler: Option<Sampler>,
    recorded: Option<std::path::PathBuf>,
    copied: Option<u32>,
    state: State,
    input: possu_capture::brush::Input,
    origin: Point,
    source: Surface,
    dim: Vec<u32>,
    frame: Surface,
    windows: Vec<(HWND, Area)>,
}
unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> i32 {
    if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
            let list = &mut *(param as *mut Vec<(HWND, Area)>);
            list.push((
                hwnd,
                Area {
                    l: r.left,
                    t: r.top,
                    r: r.right,
                    b: r.bottom,
                },
            ));
        }
    }
    1
}
fn down(v: u16) -> bool {
    unsafe { GetKeyState(v as i32) < 0 }
}
fn screen_point(p: Point, origin: Point) -> POINT {
    POINT {
        x: p.x + origin.x,
        y: p.y + origin.y,
    }
}
impl Editor {
    unsafe fn create(
        origin: Point,
        mut source: Surface,
        windows: Vec<(HWND, Area)>,
    ) -> Option<Self> {
        draw::load_font();
        let (w, h) = (source.w, source.h);
        let dim = possu_capture::pixels::Image::of(&mut source)?.dimmed()?;
        let bounds = area(0, 0, w, h);
        Some(Self {
            pointer: None,
            show_pointer: false,
            ruler: None,
            sampler: None,
            recorded: None,
            copied: None,
            state: State::new(bounds),
            input: Default::default(),
            origin,
            source,
            dim,
            frame: Surface::new(w, h)?,
            windows,
        })
    }
    unsafe fn capture() -> Option<Self> {
        let origin = pt(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        let src = Surface::new(w, h)?;
        let mut windows: Vec<(HWND, Area)> = vec![];
        EnumWindows(Some(collect), (&mut windows as *mut Vec<(HWND, Area)>) as _);
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let pointer = cursor::Snapshot::capture(origin);
        let ok = BitBlt(
            src.dc,
            0,
            0,
            w,
            h,
            dc,
            origin.x,
            origin.y,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(null_mut(), dc);
        if ok == 0 {
            return None;
        }
        let mut e = Self::create(origin, src, windows)?;
        e.pointer = pointer;
        e.state.dpi = GetDpiForSystem().max(96) as i32;
        Some(e)
    }
    #[cfg(test)]
    fn monitor_at(&self, _: Point) -> Area {
        self.state.bounds
    }

    #[cfg(not(test))]
    fn monitor_at(&self, p: Point) -> Area {
        unsafe {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let monitor = MonitorFromPoint(screen_point(p, self.origin), MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return self.state.bounds;
            }
            let r = info.rcMonitor;
            let a = area(
                r.left - self.origin.x,
                r.top - self.origin.y,
                r.right - r.left,
                r.bottom - r.top,
            );
            Area::between(
                self.state.bounds.clamp(pt(a.l, a.t)),
                self.state.bounds.clamp(pt(a.r, a.b)),
            )
        }
    }
    fn monitor(&self) -> Area {
        self.monitor_at(pt(self.state.sel.r - 1, self.state.sel.b - 1))
    }
    fn cursor_monitor(&self) -> Area {
        self.monitor_at(self.state.cursor)
    }
    fn hover(&mut self) {
        let p = screen_point(self.state.cursor, self.origin);
        self.state.sel = self
            .windows
            .iter()
            .find(|(_, a)| a.contains(pt(p.x, p.y)))
            .map(|&(mut parent, mut a)| {
                // Descend through native controls without sending messages to other processes.
                for _ in 0..16 {
                    let mut local = p;
                    let mut r = RECT::default();
                    unsafe {
                        if parent.is_null() || ScreenToClient(parent, &mut local) == 0 {
                            break;
                        }
                        let child = ChildWindowFromPointEx(
                            parent,
                            local,
                            CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT,
                        );
                        if child.is_null() || child == parent || GetWindowRect(child, &mut r) == 0 {
                            break;
                        }
                        parent = child;
                    }
                    let clipped = Area {
                        l: a.l.max(r.left),
                        t: a.t.max(r.top),
                        r: a.r.min(r.right),
                        b: a.b.min(r.bottom),
                    };
                    if !clipped.contains(pt(p.x, p.y)) {
                        break;
                    }
                    a = clipped;
                }

                let local = |x: i32, y: i32| {
                    self.state
                        .bounds
                        .clamp(pt(x - self.origin.x, y - self.origin.y))
                };
                Area::between(local(a.l, a.t), local(a.r, a.b))
            })
            .unwrap_or_else(|| self.cursor_monitor());
    }
    unsafe fn render(&mut self, chrome: bool) -> bool {
        let a = self.state.sel;
        #[cfg(not(test))]
        if chrome && self.state.drag.is_none() {
            let anchor = if self.sampler == Some(Sampler::Standalone)
                || (self.ruler.is_some() && !self.state.chosen)
            {
                self.state.cursor
            } else {
                self.state.toolbar.unwrap_or(pt(a.r - 1, a.b - 1))
            };
            let monitor =
                MonitorFromPoint(screen_point(anchor, self.origin), MONITOR_DEFAULTTONEAREST);
            let mut x = 0;
            let mut y = 0;
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 {
                let available = self.monitor_at(anchor).w().saturating_mul(96) / draw::BAR_WIDTH;
                self.state.dpi = (x as i32).clamp(96, available.clamp(96, 768));
            }
        }
        if chrome && (self.sampler.is_some() || self.ruler.is_some()) {
            if !self.frame.copy(&mut self.source, self.state.bounds, 0, 0) {
                return false;
            }
            if self.state.chosen && self.sampler != Some(Sampler::Standalone) {
                // Keep existing annotations (including redactions) visible. The
                // loupe and the committed color both read the immutable source.
                draw::annotations(&mut self.frame, a, &self.state.history, None, None, None);
                draw::toolbar(self);
            }
            if let Some(mode) = self.sampler {
                draw::sample_loupe(self, mode);
            } else {
                self.draw_measurement();
            }
            return true;
        }
        if chrome {
            self.frame.pixels().copy_from_slice(&self.dim);
        }
        if a.w() > 0 && a.h() > 0 && !self.frame.copy(&mut self.source, a, a.l, a.t) {
            return false;
        }
        // Draw before annotations so redactions remain effective.
        if self.show_pointer
            && let Some(pointer) = &self.pointer
        {
            pointer.draw(&mut self.frame, a);
        }
        let selected = if chrome { self.state.editable() } else { None };
        draw::annotations(
            &mut self.frame,
            a,
            &self.state.history,
            self.state.pending.as_ref(),
            selected,
            self.state.text.as_ref(),
        );
        if chrome {
            draw::controls(self);
            if self.state.drag.is_none()
                || !self.state.chosen
                || matches!(self.state.drag, Some(Drag::New(_) | Drag::Resize(..)))
            {
                draw::loupe(self)
            }
            draw::properties(self);
            if let Some(color) = self.copied {
                draw::copied(self, color);
            }
            if self.state.tool == Some(Tool::Eraser)
                && self.cursor_kind() == cursor::Kind::Eraser
                && self.state.sel.contains(self.state.cursor)
            {
                draw::eraser_ring(self);
            }
        }
        true
    }
    unsafe fn output(&mut self) -> Option<Surface> {
        self.state.finish();
        if !self.render(false) {
            return None;
        }
        let mut image = Surface::new(self.state.sel.w(), self.state.sel.h())?;
        image
            .copy(&mut self.frame, self.state.sel, 0, 0)
            .then_some(image)
    }
    fn motion(&mut self, p: Point) {
        if self.sampler.is_some() || self.ruler.is_some() {
            self.state.cursor = self.state.bounds.clamp(p);
            self.state.cursor = self.state.sample_point();
            self.ruler_move(self.input.shift);
            return;
        }
        match self.state.motion_with(p, self.input) {
            PointerAction::Hover => self.hover(),
            PointerAction::SelectText(x) => self.text_pointer(x, true, false),
            PointerAction::None => {}
        }
    }
    fn mark_bounds(&self, m: &Mark) -> Area {
        if m.tool == Tool::Text {
            draw::text_metrics(self.frame.dc, m).bounds
        } else {
            m.bounds()
        }
    }
    fn mark_at(&self, p: Point) -> Option<usize> {
        self.state.history.marks.iter().rposition(|m| {
            if m.tool == Tool::Text {
                self.mark_bounds(m).contains(p)
            } else {
                m.hit(p)
            }
        })
    }
    fn press(&mut self) -> Option<Action> {
        self.mouse_down(false)
    }
    fn mouse_down(&mut self, double: bool) -> Option<Action> {
        if self.ruler.is_some() {
            if !self.ruler_bar() {
                return self.ruler_press(double);
            }
            self.ruler = None;
            if draw::button(self.state.logical(self.state.cursor.x - bars(self).0.l))
                == RULER_BUTTON
            {
                return None;
            }
        }
        if self.sampler.is_some() {
            if !self.sampler_bar() {
                return self.confirm_sample(down(VK_SHIFT));
            }
            self.sampler = None;
            let x = self.state.logical(self.state.cursor.x - bars(self).0.l);
            if draw::button(x) == SAMPLER_BUTTON {
                return None;
            }
        }
        if self.state.edit_press() {
            return None;
        }
        if !self.state.typing() {
            self.state.finish();
        }
        let p = self.state.cursor;
        if self.state.chosen {
            let (bar, opts) = bars(self);
            if bar.contains(p) {
                let x = self.state.logical(p.x - bar.l);
                if x < 26 {
                    self.state.drag = Some(Drag::Toolbar(pt(p.x - bar.l, p.y - bar.t)));
                    return None;
                }
                self.state.finish_text(true);
                let btn = draw::button(x);
                if btn == RECORD_BUTTON {
                    return Some(Action::Record);
                }
                if btn == SCROLL_BUTTON {
                    return Some(Action::Scroll);
                }
                if btn == RULER_BUTTON {
                    self.ruler = Some(Ruler::default());
                    return None;
                }
                if btn == SAMPLER_BUTTON {
                    self.sampler = Some(Sampler::Editor);
                    return None;
                }
                if btn == 0 {
                    self.state.tool = None;
                    return None;
                }
                self.state.selected = None;
                let i = btn - 1;
                if i < TOOLS.len() {
                    self.state.tool = if self.state.tool == Some(TOOLS[i]) {
                        None
                    } else {
                        Some(TOOLS[i])
                    };
                } else {
                    return ACTIONS.get(btn - UNDO_BUTTON).copied();
                }
                return None;
            }
            if let Some(tool) = self.state.options_tool()
                && opts.contains(p)
            {
                let x = self.state.logical(p.x - opts.l);
                if tool == Tool::Eraser {
                    match x {
                        8..=149 => {
                            self.state.eraser_size = [12, 24, 40][((x - 8) * 3 / 142) as usize]
                        }
                        191..=274 => {
                            self.state.drag = Some(Drag::Diameter(opts.l + self.state.px(197)));
                            self.motion(p);
                        }
                        _ => {}
                    }
                    return None;
                }
                if tool.brush() {
                    match x {
                        5..=92 => self
                            .state
                            .apply_property(false, tool.palette()[((x - 5) / 22) as usize]),
                        94..=116 => self.begin_edit(false),
                        131..=298 => self
                            .state
                            .apply_property(true, (2 + 2 * ((x - 131) / 56)) as u32),
                        340..=423 => {
                            self.state.original = self
                                .state
                                .selected
                                .map(|i| self.state.history.marks[i].clone());
                            self.state.drag = Some(Drag::Flex(opts.l + self.state.px(346)));
                            self.motion(p);
                        }
                        _ => {}
                    }
                    return None;
                }
                let extra = draw::option_width_extra(self, tool);
                if tool == Tool::Number && x < 114 {
                    let (modes, split) = draw::step_switch(self, opts);
                    if modes.contains(p) {
                        self.state.step_mode(p.x >= split);
                    }
                } else if x < extra {
                    let idx = ((x - extra + 108) / 24).clamp(0, 3) as usize;
                    self.state.arrow = Arrow::STYLES[idx];
                    let arrow = self.state.arrow;
                    self.state.change_style(|m| m.arrow = arrow);
                } else {
                    if p.x >= opts.r - self.state.px(33) {
                        self.begin_edit(false);
                    } else if let Some(box_area) = self.size_box()
                        && x - extra < 95
                    {
                        if !box_area.contains(p) {
                            return None;
                        }
                        if p.x >= self.size_divider(box_area, false) {
                            self.state
                                .step_width(if p.y < (box_area.t + box_area.b) / 2 {
                                    1
                                } else {
                                    -1
                                });
                        } else {
                            self.begin_edit(true);
                        }
                    } else {
                        let i = draw::option(x - extra - if tool.numeric_width() { 3 } else { 0 });
                        if i < 3 && !tool.numeric_width() {
                            self.state.width = 2 + i as i32 * 2;
                        } else {
                            self.state.apply_property(false, COLORS[i.max(3) - 3]);
                        }
                    }
                }
                return None;
            }
            if let Some(i) = self.state.selected {
                let mark = &self.state.history.marks[i];
                let a = self.mark_bounds(mark);
                let styled = self.state.editable().is_some();
                if styled && (mark.tool == Tool::Arrow || mark.has_leader()) {
                    for (tip, q) in [(true, mark.end), (false, mark.arrow_start())] {
                        if distance(p, q) <= self.state.px(8) as f32 {
                            self.state.original = Some(mark.clone());
                            self.state.drag = Some(Drag::Anchor(i, p, tip));
                            return None;
                        }
                    }
                }
                let popup = draw::quick(
                    if mark.tool == Tool::Number {
                        mark.badge_bounds()
                    } else {
                        a
                    },
                    self,
                );
                if popup.contains(p) {
                    let x = self.state.logical(p.x - popup.l);
                    if self.state.plain_step() && draw::add_leader_button(self, popup).contains(p) {
                        self.state.step_mode(true);
                    } else if styled
                        && (mark.tool == Tool::Arrow || mark.has_leader())
                        && (34..70).contains(&x)
                    {
                        self.state.change_style(|m| m.arrow = m.arrow.next());
                    } else if x >= self.state.quick_delete_offset(mark.tool) {
                        self.state.delete_selected()
                    } else {
                        if x < 34 {
                            self.begin_edit(false);
                        } else if styled && !self.quick_size_box(popup).contains(p) {
                            return None;
                        } else if styled && p.x >= self.size_divider(popup, true) {
                            self.state.step_width(if p.y < (popup.t + popup.b) / 2 {
                                1
                            } else {
                                -1
                            });
                        } else if styled {
                            self.begin_edit(true);
                        } else {
                            let mut m = mark.clone();
                            m.width = if m.width >= 6 { 2 } else { m.width + 2 };
                            self.state.history.replace(i, m);
                        }
                    }
                    return None;
                }
                if self.state.typing() {
                    if draw::text_box(a, self.state.dpi).contains(p) {
                        self.text_pointer(p.x, down(VK_SHIFT), double);
                        self.state.drag = Some(Drag::Text);
                    } else {
                        self.state.finish_text(true);
                        if self.state.sel.contains(p)
                            && let Some(index) = self.mark_at(p)
                            && self.state.history.marks[index].tool == Tool::Text
                        {
                            self.begin_text(Some(index), Some(p.x));
                        }
                    }
                    return None;
                }
                if double && mark.tool == Tool::Text && a.contains(p) {
                    self.begin_text(Some(i), Some(p.x));
                    return None;
                }
                if !(styled && (mark.tool == Tool::Arrow || mark.has_leader()))
                    && let Some(c) = self.mark_corner(mark, a)
                {
                    self.state.original = Some(self.state.history.marks[i].clone());
                    self.state.drag = Some(Drag::Mark(i, p, Some(c), false));
                    return None;
                }
            }
            let previous = self.state.selected.take();
            if let Some(i) = self.state.handle() {
                self.state.drag = Some(Drag::Resize(i, self.state.sel));
                return None;
            }
            if self.state.sel.contains(p) {
                if self.state.tool == Some(Tool::Text) {
                    let target = self
                        .mark_at(p)
                        .filter(|&i| self.state.history.marks[i].tool == Tool::Text);
                    self.begin_text(target, Some(p.x));
                    return None;
                }
                if let Some(t) = self.state.tool {
                    let mut mark = Mark::new(
                        t,
                        p,
                        self.state.active_color(),
                        if t == Tool::Eraser {
                            self.state.eraser_size
                        } else if t.numeric_width() || t.brush() {
                            self.state.property(true) as i32
                        } else {
                            self.state.width
                        },
                    );
                    mark.dpi = self.state.dpi;
                    if t.brush() {
                        mark.start_brush(self.input, self.state.brush_settings().flex);
                    }
                    mark.arrow = self.state.arrow;
                    self.state.pending = Some(mark);
                    self.state.drag = Some(Drag::Draw);
                } else {
                    if let Some(i) = self.mark_at(p) {
                        self.state.selected = Some(i);
                        self.state.original = Some(self.state.history.marks[i].clone());
                        self.state.drag = Some(Drag::Mark(
                            i,
                            p,
                            None,
                            previous == Some(i) && self.state.history.marks[i].tool == Tool::Text,
                        ));
                    } else {
                        self.state.drag = Some(Drag::Move(p, self.state.sel))
                    }
                }
                return None;
            }
        }
        self.state.drag = Some(Drag::New(p));
        None
    }
    fn release(&mut self) {
        if let Some(r) = &mut self.ruler {
            r.dragging = false;
            return;
        }
        match self.state.drag.take() {
            Some(Drag::Flex(_)) => {
                if let (Some(i), Some(old)) = (self.state.selected, self.state.original.take())
                    && old.flex != self.state.history.marks[i].flex
                {
                    let updated = std::mem::replace(&mut self.state.history.marks[i], old);
                    self.state.history.replace(i, updated);
                }
            }
            Some(Drag::New(_)) => {
                if self.state.sel.w() < 2 || self.state.sel.h() < 2 {
                    self.hover()
                }
                self.state.chosen = true;
                self.state.tool = None;
            }
            Some(Drag::Draw) => {
                if let Some(m) = &self.state.pending
                    && m.tool == Tool::Number
                    && self.state.step_arrow
                    && !m.has_leader()
                {
                    let q = self.state.default_target(m);
                    self.state.pending.as_mut().unwrap().end = q;
                }
                self.state.finish();
            }
            Some(Drag::Mark(i, start, None, true)) if start == self.state.cursor => {
                self.state.original = None;
                self.begin_text(Some(i), Some(start.x));
            }
            Some(Drag::Mark(i, start, _, _) | Drag::Anchor(i, start, _)) => {
                if let Some(old) = self.state.original.take() {
                    let updated = std::mem::replace(&mut self.state.history.marks[i], old);
                    if start != self.state.cursor && updated.valid() {
                        self.state.history.replace(i, updated);
                    }
                }
            }
            _ => {}
        }
    }
    fn key(&mut self, k: u16) -> Option<Action> {
        if self.ruler.is_some() {
            return self.ruler_key(k, down(VK_CONTROL), down(VK_SHIFT));
        }
        if self.sampler.is_some() {
            return self.sample_key(k, down(VK_SHIFT));
        }
        if self.state.edit.is_some() {
            self.edit_key(k);
            return None;
        }
        if self.state.typing()
            && k != VK_F3
            && !(down(VK_CONTROL) && matches!(k, VK_S | VK_T | VK_Z | VK_Y))
        {
            self.text_key(k);
            return None;
        }
        if k == VK_ESCAPE {
            return Some(Action::Cancel);
        }
        if self.state.drag.is_some() {
            return None;
        }
        if down(VK_CONTROL) {
            return match k as u8 {
                b'Z' => Some(Action::Undo),
                b'Y' => Some(Action::Redo),
                b'T' => Some(Action::Pin),
                b'S' => Some(Action::Save),
                b'C' => Some(Action::Copy),
                _ => None,
            };
        }
        if k == VK_RETURN {
            if let Some(i) = self.state.selected
                && self.state.history.marks[i].tool == Tool::Text
            {
                self.begin_text(Some(i), None);
                return None;
            }
            return Some(Action::Copy);
        }
        if k == VK_F3 {
            return Some(Action::Pin);
        }
        if k == b'C' as u16 {
            return Some(Action::Color);
        }
        if !self.state.chosen {
            return None;
        }
        if k == VK_G {
            return Some(Action::Record);
        }
        if k == VK_L {
            return Some(Action::Scroll);
        }
        if k == VK_D {
            self.ruler = Some(Ruler::default());
            return None;
        }
        if k == VK_I {
            self.sampler = Some(Sampler::Editor);
            return None;
        }
        if k == VK_DELETE || k == VK_BACK {
            self.state.delete_selected();
            return None;
        }
        if k == b'V' as u16 {
            self.state.tool = None;
            return None;
        }
        let k = if k == b'B' as u16 { b'P' as u16 } else { k };
        if let Some(i) = KEYS.iter().position(|&v| v as u16 == k) {
            self.state.selected = None;
            self.state.tool = Some(TOOLS[i]);
            return None;
        }
        let delta = match k {
            VK_LEFT => pt(-1, 0),
            VK_RIGHT => pt(1, 0),
            VK_UP => pt(0, -1),
            VK_DOWN => pt(0, 1),
            _ => return None,
        };
        self.state.sel = if down(VK_SHIFT) {
            self.state.sel.resize(
                4,
                self.state
                    .bounds
                    .clamp(pt(self.state.sel.r + delta.x, self.state.sel.b + delta.y)),
            )
        } else {
            self.state.sel.moved(delta, self.state.bounds)
        };
        None
    }
}

const SENT_CHARACTER: u32 = WM_APP + 1;
use crate::popup::{CAPTURE_CLASS as CLASS, CAPTURE_TITLE};
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_LAYERED as isize != 0
        && let Some(result) = pinned::message(hwnd, msg, w, l)
    {
        return result;
    }
    match msg {
        #[cfg(test)]
        WM_PRINTCLIENT if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 => {
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let dc = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
            BitBlt(w as HDC, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY) as _
        }
        // Some IMEs send characters synchronously through DefWindowProc.
        // Queue them for the same editor path as translated keyboard input.
        WM_CHAR | WM_IME_CHAR => {
            PostMessageW(hwnd, SENT_CHARACTER, w, l);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
unsafe fn present(hwnd: HWND, image: &Surface, w: i32, h: i32) {
    let dc = GetDC(hwnd);
    if !dc.is_null() {
        if w == image.w && h == image.h {
            BitBlt(dc, 0, 0, w, h, image.dc, 0, 0, SRCCOPY);
        } else {
            SetStretchBltMode(dc, HALFTONE);
            StretchBlt(dc, 0, 0, w, h, image.dc, 0, 0, image.w, image.h, SRCCOPY);
        }
        ReleaseDC(hwnd, dc);
    }
    ValidateRect(hwnd, null());
}
unsafe fn alert(hwnd: HWND, s: &str) {
    MessageBoxW(
        hwnd,
        wide(s).as_ptr(),
        windows_sys::w!("Possu"),
        MB_OK | MB_ICONERROR | MB_TOPMOST,
    );
}
mod pinned;
use pinned::pin;

// Consume only pen input for the two pressure tools. Other pointer types keep
// the standard Windows mouse promotion path (including touch and double-click).
unsafe fn pen_event(
    hwnd: HWND,
    msg: &MSG,
    active: &mut Option<u32>,
) -> Option<(u32, Point, Option<f32>)> {
    use windows_sys::Win32::UI::Input::Pointer::*;
    let id = msg.wParam as u16 as u32;
    let event = match msg.message {
        WM_POINTERDOWN if active.is_none() => WM_LBUTTONDOWN,
        WM_POINTERUPDATE if *active == Some(id) => WM_MOUSEMOVE,
        WM_POINTERUP if *active == Some(id) => WM_LBUTTONUP,
        _ => return None,
    };
    let mut info = POINTER_PEN_INFO::default();
    if GetPointerPenInfo(id, &mut info) == 0 {
        return None;
    }
    let mut pos = info.pointerInfo.ptPixelLocation;
    if ScreenToClient(hwnd, &mut pos) == 0 {
        return None;
    }
    *active = if event == WM_LBUTTONUP {
        None
    } else {
        Some(id)
    };
    let pressure = (info.penMask & PEN_MASK_PRESSURE != 0 && info.pressure > 0)
        .then_some(info.pressure as f32 / 1024.);
    Some((event, pt(pos.x, pos.y), pressure))
}

unsafe fn edit(hwnd: HWND, e: &mut Editor) -> Option<Surface> {
    let shortcut = crate::pin_shortcut::Shortcut::load();
    let mut cursors = cursor::Cursors::new(hwnd);
    cursors.update(e);
    let mut pen = None;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut action = None;
        let stylus = if pen.is_some() || e.state.tool.is_some_and(Tool::brush) {
            pen_event(hwnd, &msg, &mut pen)
        } else {
            None
        };
        let event = stylus.map_or(msg.message, |v| v.0);
        match event {
            WM_POINTERCAPTURECHANGED if pen == Some(msg.wParam as u16 as u32) => {
                pen = None;
                e.release();
            }
            WM_TIMER if msg.wParam == SAMPLE_TIMER => {
                KillTimer(hwnd, SAMPLE_TIMER);
                e.copied = None;
                if let Some(r) = &mut e.ruler {
                    r.copied = false;
                }
            }
            WM_RBUTTONUP if e.ruler.is_some() && e.state.chosen => {
                e.ruler = None;
                ReleaseCapture();
            }
            WM_RBUTTONUP if e.sampler == Some(Sampler::Editor) => {
                e.motion(pt(
                    msg.lParam as i16 as i32,
                    (msg.lParam >> 16) as i16 as i32,
                ));
                action = Some(Action::CopySample);
            }
            WM_RBUTTONUP if e.state.edit.is_some() => e.state.end_edit(false),
            WM_RBUTTONUP if e.state.typing() => e.state.finish_text(false),
            WM_MOUSEWHEEL if e.ruler.is_none() && e.sampler.is_none() && e.over_width_control() => {
                e.state
                    .step_width(((msg.wParam >> 16) as i16).signum() as i32);
            }
            WM_DISPLAYCHANGE | WM_RBUTTONUP => break,
            WM_PAINT => {
                present(hwnd, &e.frame, e.state.bounds.w(), e.state.bounds.h());
                continue;
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_LBUTTONDBLCLK => {
                let p = stylus.map_or_else(
                    || pt(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32),
                    |v| v.1,
                );
                e.input = possu_capture::brush::Input {
                    time_ms: msg.time,
                    pressure: stylus.and_then(|v| v.2),
                    shift: down(VK_SHIFT),
                };
                // Keep the live sampler in sync with the pixel copied by C.
                let idle = e.state.cursor == p;
                e.motion(p);
                match event {
                    WM_LBUTTONDBLCLK
                        if e.ruler.is_none()
                            && e.sampler.is_none()
                            && e.state.edit.is_none()
                            && e.state.chosen
                            && e.state.sel.contains(p)
                            && e.state.tool.is_none()
                            && !bars(e).0.contains(p)
                            && (e.state.options_tool().is_none() || !bars(e).1.contains(p))
                            && e.state.selected.is_none()
                            && e.mark_at(p).is_none() =>
                    {
                        action = Some(Action::Copy)
                    }
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                        action = if event == WM_LBUTTONDBLCLK {
                            e.mouse_down(true)
                        } else {
                            e.press()
                        };
                        if stylus.is_none() && (e.state.drag.is_some() || e.measuring()) {
                            SetCapture(hwnd);
                        }
                    }
                    WM_LBUTTONUP => {
                        if e.measuring()
                            && !e.state.chosen
                            && e.ruler
                                .as_ref()
                                .and_then(|r| r.measurement)
                                .is_some_and(|m| m.start != m.end)
                        {
                            action = Some(Action::CopyDistance);
                        }
                        e.release();
                        if stylus.is_none() {
                            ReleaseCapture();
                        }
                    }
                    _ if idle => continue,
                    _ => {}
                }
            }
            WM_KEYUP if e.measuring() && msg.wParam as u16 == VK_SHIFT => e.ruler_move(false),
            WM_KEYDOWN | WM_SYSKEYDOWN | crate::pins::ENABLE
                if e.sampler.is_none()
                    && e.ruler.is_none()
                    && !e.state.typing()
                    && e.state.edit.is_none()
                    && (event == crate::pins::ENABLE || shortcut.matches(msg.wParam as u16)) =>
            {
                if msg.lParam & (1 << 30) == 0 && e.state.drag.is_none() {
                    e.show_pointer = !e.show_pointer;
                }
            }
            WM_KEYDOWN => {
                let k = msg.wParam as u16;
                if e.state.typing()
                    && e.state.edit.is_none()
                    && !matches!(k, VK_RETURN | VK_BACK | VK_ESCAPE)
                    && !down(VK_CONTROL)
                {
                    TranslateMessage(&msg);
                }
                let dragging = e.measuring();
                action = e.key(k);
                if dragging && !e.measuring() {
                    ReleaseCapture();
                }
            }
            WM_CHAR | WM_IME_CHAR | SENT_CHARACTER => e.state.character(msg.wParam as u16),
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
        }
        match action {
            Some(Action::Undo) => {
                e.state.finish();
                e.state.selected = None;
                e.state.history.undo();
            }
            Some(Action::Redo) => {
                e.state.finish();
                e.state.selected = None;
                e.state.history.redo();
            }
            Some(Action::Cancel) => break,
            Some(Action::Record) => {
                e.state.finish();
                match record::run(hwnd, e) {
                    Ok(()) => break,
                    Err(reason) => alert(hwnd, &reason),
                }
            }
            Some(Action::Scroll) => {
                e.state.finish();
                match scroll::run(hwnd, e, &mut cursors) {
                    scroll::Exit::Back => {}
                    scroll::Exit::Done => break,
                    scroll::Exit::Pin(image) => return Some(image),
                }
            }
            Some(Action::CopyDistance) => {
                if let Some(r) = &mut e.ruler
                    && let Some(m) = r.measurement
                {
                    if crate::clipboard::copy(&m.readout()).is_ok() {
                        r.copied = true;
                        SetTimer(hwnd, SAMPLE_TIMER, 1200, None);
                    } else {
                        alert(hwnd, "无法复制测距读数");
                    }
                }
            }
            Some(Action::CopySample) => {
                if let Some(color) = e.source.sample(e.state.sample_point())
                    && surface::copy_rgb(color)
                {
                    e.sampler = None;
                    e.copied = Some(color);
                    SetTimer(hwnd, SAMPLE_TIMER, 1200, None);
                } else {
                    alert(hwnd, "无法复制色值");
                }
            }
            Some(Action::Color) => {
                if e.source
                    .sample(e.state.sample_point())
                    .is_some_and(surface::copy_rgb)
                {
                    break;
                } else {
                    alert(hwnd, "无法复制色值")
                }
            }
            Some(Action::Copy) => {
                e.state.finish();
                if !e.render(false) {
                    alert(hwnd, "无法生成截图，请缩小选区。")
                } else if e.frame.clipboard(hwnd, e.state.sel) {
                    break;
                } else {
                    alert(hwnd, "剪贴板不可用，请重试。")
                }
            }
            Some(op) => {
                if let Some(mut image) = e.output() {
                    match op {
                        Action::Pin => return Some(image),
                        Action::Save => match image.save(hwnd) {
                            Some(true) => break,
                            None => {}
                            Some(false) => alert(hwnd, "无法保存 PNG，请检查路径和可用空间。"),
                        },
                        _ => {}
                    }
                } else {
                    alert(hwnd, "无法生成截图，请缩小选区。")
                }
            }
            None => {}
        }
        cursors.update(e);
        e.render(true);
        e.position_ime(hwnd);
        present(hwnd, &e.frame, e.state.bounds.w(), e.state.bounds.h());
    }
    None
}

unsafe fn window(e: &mut Editor) -> Option<HWND> {
    let instance = GetModuleHandleW(null());
    let cls = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_CROSS),
        lpszClassName: CLASS,
        ..Default::default()
    };
    RegisterClassW(&cls);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        CLASS,
        CAPTURE_TITLE,
        WS_POPUP,
        e.origin.x,
        e.origin.y,
        e.state.bounds.w(),
        e.state.bounds.h(),
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return None;
    }
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    e.motion(pt(p.x - e.origin.x, p.y - e.origin.y));
    e.render(true);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    present(hwnd, &e.frame, e.state.bounds.w(), e.state.bounds.h());
    Some(hwnd)
}

/// Run on the main thread of a dedicated short-lived process. A pinned image
/// outlives its editor and does not hold the capture lock or the desktop DIBs.
pub fn run() {
    run_mode(|_| {})
}
pub fn run_sampler() {
    run_mode(|e| e.sampler = Some(Sampler::Standalone))
}
pub fn run_ruler() {
    run_mode(|e| e.ruler = Some(Ruler::default()))
}
pub fn run_recordings() {
    history_loop(None)
}
fn history_loop(mut latest: Option<std::path::PathBuf>) {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    draw::load_font();
    while let Some(region) = record::preview::run(latest.take()) {
        latest = capture_once(|_| {}, region);
        if latest.is_none() {
            break;
        }
    }
}
fn run_mode(init: fn(&mut Editor)) {
    if let Some(path) = capture_once(init, None) {
        history_loop(Some(path))
    }
}
fn capture_once(init: fn(&mut Editor), region: Option<Area>) -> Option<std::path::PathBuf> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex = CreateMutexW(null(), 0, windows_sys::w!("Local\\Possu.Capture.Active"));
        if mutex.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            let existing = FindWindowW(CLASS, CAPTURE_TITLE);
            if !existing.is_null() {
                SetForegroundWindow(existing);
            }
            return None;
        }
        let mut editor = Editor::capture();
        if let Some(e) = &mut editor {
            init(e);
        }
        if let Some(e) = editor.as_mut()
            && let Some(hwnd) = window(e)
        {
            let pinned = if let Some(rect) = region.and_then(|r| record::restore(e, r)) {
                e.state.sel = rect;
                e.state.chosen = true;
                match record::run(hwnd, e) {
                    Ok(()) => None,
                    Err(err) => {
                        alert(hwnd, &err);
                        edit(hwnd, e)
                    }
                }
            } else {
                edit(hwnd, e)
            };
            let recorded = e.recorded.take();

            let origin = pt(e.origin.x + e.state.sel.l, e.origin.y + e.state.sel.t);
            drop(editor);
            SetWindowTextW(hwnd, windows_sys::w!("Possu Pin"));
            CloseHandle(mutex);
            if let Some(image) = pinned {
                pin(hwnd, image, origin)
            }
            DestroyWindow(hwnd);
            // The recording preview has its own message loop on this thread.
            PeekMessageW(&mut MSG::default(), null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE);
            recorded
        } else {
            CloseHandle(mutex);
            alert(null_mut(), "无法截取当前桌面。");
            None
        }
    }
}

#[cfg(test)]
mod tests;
