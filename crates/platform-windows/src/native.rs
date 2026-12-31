#![allow(unsafe_op_in_unsafe_fn)]
use possu_capture::model::*;
use possu_capture::overlay::KeyCode;
use possu_capture::screen::{Desktop, Display, Region, nearest};
use possu_capture::window::SnapWindow;
#[cfg(test)]
use std::ptr::null_mut;
#[cfg(test)]
use windows_sys::Win32::Foundation::*;
#[cfg(test)]
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};
#[cfg(test)]
use {std::ptr::null, windows_sys::Win32::System::LibraryLoader::GetModuleHandleW};
mod cursor;
mod ocr;
mod record;
mod ruler;
mod scroll;
const RECORD_BUTTON: usize = SCROLL_BUTTON + 1;
const OCR_BUTTON: usize = RECORD_BUTTON + 1;
const UNDO_BUTTON: usize = OCR_BUTTON + 1;
const REDO_BUTTON: usize = UNDO_BUTTON + 1;
const SCROLL_BUTTON: usize = RULER_BUTTON + 1;
mod sampler;
use ruler::Ruler;
const RULER_BUTTON: usize = SAMPLER_BUTTON + 1;
use sampler::Sampler;
const SAMPLER_BUTTON: usize = TOOLS.len() + 1;

mod properties;
mod text;
use properties::Field;
mod surface;
use surface::Surface;
#[cfg(test)]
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
    Ocr,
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
// Unadorned crop through the first `count` marks. Editing an existing
// badge keeps later marks above it, including opaque redactions.
struct Layer {
    hover: Option<draw::StepHover>,
    image: Surface,
    crop: Area,
    count: usize,
    steps: usize,
}
struct Editor {
    instance: Option<cpui_desktop::SingleInstance>,
    ctrl: bool,
    warp: Option<Point>,
    pointer: Option<possu_capture::raster::PointerImage>,
    show_pointer: bool,
    ruler: Option<Ruler>,
    sampler: Option<Sampler>,
    recorded: Option<std::path::PathBuf>,
    copied: Option<u32>,
    ocr: ocr::Status,
    results: Option<ocr::results::Results>,
    state: State,
    input: possu_capture::brush::Input,
    origin: Point,
    monitors: Vec<Display>,
    source: Surface,
    dim: Vec<u32>,
    frame: Surface,
    windows: Vec<SnapWindow>,
}
fn screen_point(p: Point, origin: Point) -> Point {
    Point {
        x: p.x + origin.x,
        y: p.y + origin.y,
    }
}
impl Editor {
    fn create(origin: Point, mut source: Surface, windows: Vec<SnapWindow>) -> Option<Self> {
        let (w, h) = (source.w, source.h);
        let dim = possu_capture::pixels::Image::of(&mut source)?.dimmed()?;
        let bounds = area(0, 0, w, h);
        Some(Self {
            instance: None,
            ctrl: false,
            warp: None,
            pointer: None,
            show_pointer: false,
            ruler: None,
            sampler: None,
            recorded: None,
            copied: None,
            ocr: ocr::Status::Idle,
            results: None,
            state: State::new(bounds),
            input: Default::default(),
            origin,
            monitors: Vec::new(),
            source,
            dim,
            frame: Surface::software(w, h)?,
            windows,
        })
    }
    fn capture() -> Option<Self> {
        let desktop = Desktop::open()?;
        let bounds = desktop.bounds();
        let origin = pt(bounds.l, bounds.t);
        let mut src = Surface::software(bounds.w(), bounds.h())?;
        let mut e = std::thread::scope(|scope| {
            let worker = std::thread::Builder::new().spawn_scoped(scope, backend::snap::snapshot);
            let pointer = cursor::capture(origin);
            if !desktop.region(bounds)?.read(&mut src) {
                return None;
            }
            let mut e = Self::create(origin, src, Vec::new())?;
            e.pointer = pointer;
            e.windows = match worker {
                Ok(task) => task.join().unwrap_or_default(),
                Err(_) => backend::snap::snapshot(),
            };
            Some(e)
        })?;
        e.monitors = desktop.local_monitors();
        e.state.dpi = nearest(desktop.displays(), pt(0, 0))?.dpi;
        Some(e)
    }
    fn monitor_at(&self, p: Point) -> Area {
        nearest(&self.monitors, p).map_or(self.state.bounds, |m| m.rect)
    }
    fn monitor(&self) -> Area {
        self.monitor_at(pt(self.state.sel.r - 1, self.state.sel.b - 1))
    }
    fn cursor_monitor(&self) -> Area {
        self.monitor_at(self.state.cursor)
    }
    fn snap_window(&self, cursor: Point) -> Option<(&SnapWindow, Point)> {
        SnapWindow::at(&self.windows, cursor, self.origin)
    }
    fn hover(&mut self) {
        self.state.sel = self
            .snap_window(self.state.cursor)
            .map(|(window, point)| window.selection(point, self.origin, self.state.bounds))
            .unwrap_or_else(|| self.cursor_monitor());
    }
    fn render(&mut self, chrome: bool) -> bool {
        self.render_scene(chrome, None)
    }
    fn render_scene(&mut self, chrome: bool, mut cache: Option<&mut Option<Layer>>) -> bool {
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
            if let Some(display) = nearest(&self.monitors, anchor) {
                let available = display.rect.w().saturating_mul(96) / draw::BAR_WIDTH;
                self.state.dpi = display.dpi.min(available.clamp(96, 768));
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
        let crop = area(0, 0, a.w(), a.h());
        if chrome {
            // The crop will be overwritten. Only restore the dimmed margins.
            let w = self.frame.w as usize;
            let pixels = self.frame.pixels();
            if a.l >= 0
                && a.t >= 0
                && a.r <= w as i32
                && a.b <= self.source.h
                && a.w() > 0
                && a.h() > 0
            {
                let top = a.t as usize * w;
                let bottom = a.b as usize * w;
                pixels[..top].copy_from_slice(&self.dim[..top]);
                pixels[bottom..].copy_from_slice(&self.dim[bottom..]);
                for (row, dim) in pixels[top..bottom]
                    .chunks_exact_mut(w)
                    .zip(self.dim[top..bottom].chunks_exact(w))
                {
                    row[..a.l as usize].copy_from_slice(&dim[..a.l as usize]);
                    row[a.r as usize..].copy_from_slice(&dim[a.r as usize..]);
                }
            } else {
                pixels.copy_from_slice(&self.dim);
            }
        }
        let marks = &self.state.history.marks;
        let selected = if chrome { self.state.editable() } else { None };
        let split = if cache.is_some() {
            self.state
                .selected
                .filter(|&i| marks[i].tool == Tool::Number)
                .unwrap_or(marks.len())
        } else {
            0
        };
        let mut steps = None;
        if let Some(layer) = cache.as_deref_mut().and_then(Option::as_mut)
            && layer.crop == a
            && layer.count <= split
            && self.frame.copy(&mut layer.image, crop, a.l, a.t)
        {
            // A click or release can append a step without a preview frame.
            if layer.count < split {
                layer.steps = draw::marks(
                    &mut self.frame,
                    a,
                    &marks[layer.count..split],
                    None,
                    None,
                    None,
                    layer.steps,
                );
                layer.count = split;
                layer.image.copy(&mut self.frame, a, 0, 0);
            }
            steps = Some(layer.steps);
        }
        if steps.is_none() {
            if a.w() > 0 && a.h() > 0 && !self.frame.copy(&mut self.source, a, a.l, a.t) {
                return false;
            }
            // Draw before annotations so redactions remain effective.
            if self.show_pointer
                && let Some(pointer) = &self.pointer
            {
                pointer.draw(&mut self.frame, a);
            }
            if let Some(slot) = cache.as_deref_mut() {
                let n = draw::marks(&mut self.frame, a, &marks[..split], None, None, None, 0);
                steps = Some(n);
                *slot = Surface::software(a.w(), a.h()).and_then(|mut image| {
                    image.copy(&mut self.frame, a, 0, 0).then_some(Layer {
                        hover: None,
                        image,
                        crop: a,
                        count: split,
                        steps: n,
                    })
                });
            }
        }
        draw::marks(
            &mut self.frame,
            a,
            &marks[split..],
            self.state.pending.as_ref(),
            selected.and_then(|i| i.checked_sub(split)),
            self.state.text.as_ref(),
            steps.unwrap_or(0),
        );
        if chrome {
            draw::controls(self);
            if matches!(self.ocr, ocr::Status::Working(_)) {
                ocr::feedback(self);
                return true;
            }
            if self.state.drag.is_none()
                || !self.state.chosen
                || matches!(self.state.drag, Some(Drag::New(_) | Drag::Resize(..)))
            {
                draw::loupe(self, cache.and_then(Option::as_mut))
            }
            draw::properties(self);
            ocr::feedback(self);
            if let Some(color) = self.copied {
                draw::copied(self, color);
            }
            if self.state.tool == Some(Tool::Eraser)
                && self.cursor_kind() == cursor::Kind::Eraser
                && self.state.sel.contains(self.state.cursor)
            {
                draw::brush_ring(self, self.state.eraser_size, self.state.cursor);
            } else if self.state.mosaic_brush
                && self.state.tool == Some(Tool::Mosaic)
                && (self.state.drag.is_none() || self.state.pending.is_some())
                && self.cursor_kind() == cursor::Kind::Mosaic
            {
                draw::mosaic_ring(self);
            }
        }
        true
    }
    fn output(&mut self) -> Option<Surface> {
        self.state.finish();
        if !self.render(false) {
            return None;
        }
        let mut image = Surface::software(self.state.sel.w(), self.state.sel.h())?;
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
            draw::text_metrics(m).bounds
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
                return self.confirm_sample(self.input.shift);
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
                if btn == OCR_BUTTON {
                    return Some(Action::Ocr);
                }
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
                    self.state.mosaic_brush = false;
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
                if tool == Tool::Mosaic {
                    if let Some(i) = draw::mosaic_cells(self, opts)
                        .iter()
                        .position(|a| a.contains(p))
                    {
                        match i {
                            0 | 1 => self.state.mosaic_brush = i == 1,
                            _ if self.state.mosaic_brush => {
                                self.state.mosaic_width = 2 * (i as i32 - 1)
                            }
                            _ => {}
                        }
                    }
                    if self.state.mosaic_brush || x < draw::MOSAIC_MODES {
                        return None;
                    }
                }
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
                        self.text_pointer(p.x, self.input.shift, double);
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
                        if t == Tool::Mosaic && self.state.mosaic_brush {
                            self.state.mosaic_width
                        } else if t == Tool::Eraser {
                            self.state.eraser_size
                        } else if t.numeric_width() || t.brush() {
                            self.state.property(true) as i32
                        } else {
                            self.state.width
                        },
                    );
                    mark.dpi = self.state.dpi;
                    mark.mosaic_brush = t == Tool::Mosaic && self.state.mosaic_brush;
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
    fn key(&mut self, k: KeyCode) -> Option<Action> {
        let k = match k {
            KeyCode::NumpadEnter => KeyCode::Enter,
            key => key,
        };
        if self.ruler.is_some() {
            return self.ruler_key(k, self.ctrl, self.input.shift);
        }
        if self.sampler.is_some() {
            return self.sample_key(k, self.input.shift);
        }
        if self.state.edit.is_some() {
            self.edit_key(k);
            return None;
        }
        if self.state.typing()
            && k != KeyCode::F3
            && !(self.ctrl
                && matches!(
                    k,
                    KeyCode::KeyS | KeyCode::KeyT | KeyCode::KeyZ | KeyCode::KeyY
                ))
        {
            self.text_key(k);
            return None;
        }
        if k == KeyCode::Escape {
            return Some(Action::Cancel);
        }
        if self.state.drag.is_some() {
            return None;
        }
        if self.ctrl {
            return match k {
                KeyCode::KeyZ => Some(Action::Undo),
                KeyCode::KeyY => Some(Action::Redo),
                KeyCode::KeyT => Some(Action::Pin),
                KeyCode::KeyS => Some(Action::Save),
                KeyCode::KeyC => Some(Action::Copy),
                _ => None,
            };
        }
        if k == KeyCode::Enter {
            if let Some(i) = self.state.selected
                && self.state.history.marks[i].tool == Tool::Text
            {
                self.begin_text(Some(i), None);
                return None;
            }
            return Some(Action::Copy);
        }
        if k == KeyCode::F3 {
            return Some(Action::Pin);
        }
        if k == KeyCode::KeyC {
            return Some(Action::Color);
        }
        if !self.state.chosen {
            return None;
        }
        if k == KeyCode::KeyW {
            return Some(Action::Ocr);
        }
        if k == KeyCode::KeyG {
            return Some(Action::Record);
        }
        if k == KeyCode::KeyL {
            return Some(Action::Scroll);
        }
        if k == KeyCode::KeyD {
            self.ruler = Some(Ruler::default());
            return None;
        }
        if k == KeyCode::KeyI {
            self.sampler = Some(Sampler::Editor);
            return None;
        }
        if k == KeyCode::Delete || k == KeyCode::Backspace {
            self.state.delete_selected();
            return None;
        }
        if k == KeyCode::KeyV {
            self.state.tool = None;
            return None;
        }
        if let Some(tool) = possu_capture::keyboard::tool(k) {
            self.state.selected = None;
            if tool == Tool::Mosaic {
                self.state.mosaic_brush = if self.state.tool == Some(tool) {
                    !self.state.mosaic_brush
                } else {
                    self.input.shift
                };
            }
            self.state.tool = Some(tool);
            return None;
        }
        let delta = match k {
            KeyCode::ArrowLeft => pt(-1, 0),
            KeyCode::ArrowRight => pt(1, 0),
            KeyCode::ArrowUp => pt(0, -1),
            KeyCode::ArrowDown => pt(0, 1),
            _ => return None,
        };
        self.state.sel = if self.input.shift {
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

mod backend;
#[cfg(test)]
use crate::popup::CAPTURE_TITLE;
use backend::{Raw, create};
use possu_capture::modal::{Modal as ToolWindow, Role};
use possu_capture::window::{Event, Key};
fn alert(message: &str) {
    if let Err(err) = crate::popup::ask(crate::popup::Request::Error(message.into())) {
        eprintln!("Possu: {message} ({err})");
    }
}
fn mouse_position(origin: Point) -> Point {
    winput::Mouse::position().map_or(pt(0, 0), |(x, y)| pt(x - origin.x, y - origin.y))
}
mod pinned;
use pinned::pin;

mod session;
use session::edit;
#[cfg(test)]
unsafe fn window(e: &mut Editor) -> Option<ToolWindow> {
    let window = create(
        Role::Capture,
        area(
            e.origin.x,
            e.origin.y,
            e.state.bounds.w(),
            e.state.bounds.h(),
        ),
    )?;

    e.motion(mouse_position(e.origin));
    e.render(true);
    window.show();
    window.present(e.frame.rgb(), (e.frame.w, e.frame.h));
    Some(window)
}

/// Run on the main thread of a dedicated short-lived process. A pinned image
/// outlives its editor and does not hold the capture lock or desktop buffers.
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
    if let Err(err) = possu_capture::overlay::initialize(session::configure_loop) {
        alert(&format!("无法初始化屏幕工具，{err}"));
        return None;
    }
    unsafe {
        let instance =
            match cpui_desktop::SingleInstance::acquire_with("com.possu.capture", ["--activate"]) {
                Ok(cpui_desktop::Acquired::Held(instance)) => instance,
                Ok(cpui_desktop::Acquired::Forwarded) => return None,
                Err(err) => {
                    alert(&format!("无法启动截图会话，{err}"));
                    return None;
                }
            };
        let mut editor = Editor::capture();
        if let Some(e) = &mut editor {
            e.instance = Some(instance);
            init(e);
        }
        if let Some(e) = editor.as_mut() {
            let pinned = if let Some(rect) = region.and_then(|r| record::restore(e, r)) {
                e.state.sel = rect;
                e.state.chosen = true;
                let result = record::run(e, None);
                match result {
                    Ok(()) => None,
                    Err(err) => {
                        alert(&err);
                        edit(e)
                    }
                }
            } else {
                edit(e)
            };
            let recorded = e.recorded.take();

            let origin = pt(e.origin.x + e.state.sel.l, e.origin.y + e.state.sel.t);
            drop(editor);

            if let Some(image) = pinned {
                pin(image, origin)
            }
            recorded
        } else {
            alert("无法截取当前桌面。");
            None
        }
    }
}

#[cfg(test)]
mod tests;
