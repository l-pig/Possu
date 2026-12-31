//! Portable capture editor. Screen capture, monitor queries and glyph advances belong to the host.
use crate::{
    color::Hsv,
    model::*,
    properties::{Edit, Field, area},
    text::TextEdit,
};
#[derive(Clone, Copy)]
pub enum Drag {
    New(Point),
    Move(Point, Area),
    Resize(usize, Area),
    Draw,
    Picker,
    Flex(i32),
    Diameter(i32),
    Toolbar(Point),
    Anchor(usize, Point, bool),
    Mark(usize, Point, Option<usize>, bool),
    Text,
}
pub struct State {
    pub dpi: i32,
    pub bounds: Area,
    pub sel: Area,
    pub cursor: Point,
    pub chosen: bool,
    pub toolbar: Option<Point>,
    pub selected: Option<usize>,
    pub original: Option<Mark>,
    pub drag: Option<Drag>,
    pub tool: Option<Tool>,
    pub color: u32,
    pub eraser_size: i32,
    pub mosaic_brush: bool,
    pub mosaic_width: i32,
    pub ink: crate::brush::Settings,
    pub highlight: crate::brush::Settings,
    pub number_color: u32,
    pub arrow_width: i32,
    pub shape_width: i32,
    pub edit: Option<Edit>,
    pub arrow: Arrow,
    pub step_arrow: bool,
    pub width: i32,
    pub history: History,
    pub pending: Option<Mark>,
    pub text: Option<TextEdit>,
    pub font_size: i32,
}
impl Tool {
    pub fn numeric_width(self) -> bool {
        matches!(
            self,
            Self::Rect | Self::Oval | Self::Arrow | Self::Number | Self::Text
        )
    }
    pub fn delete_offset(self) -> i32 {
        if self == Self::Text {
            111
        } else if self.is_shape() {
            103
        } else if self.numeric_width() {
            136
        } else {
            66
        }
    }

    pub fn is_shape(&self) -> bool {
        matches!(self, Self::Rect | Self::Oval)
    }
}

pub enum PointerAction {
    Hover,
    SelectText(i32),
    None,
}
impl State {
    pub fn new(bounds: Area) -> Self {
        Self {
            dpi: 96,
            bounds,
            sel: bounds,
            cursor: pt(0, 0),
            chosen: false,
            toolbar: None,
            selected: None,
            original: None,
            drag: None,
            tool: None,
            color: COLORS[0],
            eraser_size: 24,
            mosaic_brush: false,
            mosaic_width: 4,
            ink: Tool::Pen.defaults(),
            highlight: Tool::Highlighter.defaults(),
            number_color: COLORS[1],
            arrow_width: 2,
            shape_width: 2,
            edit: None,
            arrow: Arrow::default(),
            step_arrow: false,
            width: 2,
            history: History::default(),
            pending: None,
            text: None,
            font_size: 20,
        }
    }
    pub fn px(&self, v: i32) -> i32 {
        (v * self.dpi + 48) / 96
    }
    pub fn logical(&self, v: i32) -> i32 {
        (v * 96 + self.dpi / 2) / self.dpi
    }

    pub fn shape_handles(&self, a: Area) -> Area {
        let inset = self.px(2).min(a.w() / 2).min(a.h() / 2);
        area(
            a.l + inset,
            a.t + inset,
            a.w() - 2 * inset,
            a.h() - 2 * inset,
        )
    }

    pub fn step_outline(&self, a: Area) -> Area {
        let gap = self.px(5);
        area(a.l - gap, a.t - gap, a.w() + 2 * gap, a.h() + 2 * gap)
    }

    pub fn editable(&self) -> Option<usize> {
        self.selected.filter(|&i| {
            (self.tool.is_none() || self.typing()) && self.history.marks[i].tool.numeric_width()
        })
    }
    pub fn options_tool(&self) -> Option<Tool> {
        self.tool.or_else(|| {
            self.selected
                .map(|i| self.history.marks[i].tool)
                .filter(|t| t.numeric_width() || t.brush())
        })
    }
    pub fn change_style(&mut self, change: impl FnOnce(&mut Mark)) {
        if let Some(i) = self.editable() {
            let mut m = self.history.marks[i].clone();
            change(&mut m);
            self.history.replace(i, m);
        }
    }
    pub fn default_target(&self, m: &Mark) -> Point {
        let p = m.start;
        let d = self.px(81).max(m.radius() * 3);
        [
            pt(p.x - d, p.y),
            pt(p.x, p.y + d),
            pt(p.x + d, p.y),
            pt(p.x, p.y - d),
        ]
        .map(|q| self.sel.clamp(q))
        .into_iter()
        .max_by_key(|q| distance(p, *q) as i32)
        .unwrap()
    }
    // Existing steps keep their own mode independently of the next drawing.
    pub fn plain_step(&self) -> bool {
        self.options_tool() == Some(Tool::Number)
            && !self
                .editable()
                .map_or(self.step_arrow, |i| self.history.marks[i].has_leader())
    }

    pub fn quick_delete_offset(&self, tool: Tool) -> i32 {
        if self.plain_step() {
            169
        } else {
            tool.delete_offset()
        }
    }

    pub fn step_mode(&mut self, enabled: bool) {
        self.step_arrow = enabled;
        if let Some(i) = self.editable() {
            let m = &self.history.marks[i];
            if m.tool == Tool::Number && enabled != m.has_leader() {
                let end = if enabled {
                    self.default_target(m)
                } else {
                    m.start
                };
                self.change_style(|m| m.end = end);
            }
        }
    }
    pub fn brush_settings(&self) -> crate::brush::Settings {
        if let Some(i) = self.selected {
            let m = &self.history.marks[i];
            crate::brush::Settings {
                color: m.color,
                width: m.width,
                flex: m.flex,
            }
        } else if self.tool == Some(Tool::Highlighter) {
            self.highlight
        } else {
            self.ink
        }
    }
    pub fn brush_mut(&mut self) -> &mut crate::brush::Settings {
        if self.tool == Some(Tool::Highlighter) {
            &mut self.highlight
        } else {
            &mut self.ink
        }
    }
    pub fn active_color(&self) -> u32 {
        if self.tool.is_some_and(Tool::brush) {
            return self.brush_settings().color;
        }
        if self.tool == Some(Tool::Number) {
            self.number_color
        } else {
            self.color
        }
    }
    pub fn finish(&mut self) {
        if let Some(m) = self.pending.take() {
            if m.tool == Tool::Eraser {
                self.history.erase(crate::eraser::Cut::new(&m, self.sel));
            } else {
                self.history.commit(m);
            }
        }
        self.finish_text(true);
    }
    pub fn handle(&self) -> Option<usize> {
        self.sel.handles().iter().position(|p| {
            (p.x - self.cursor.x).abs() <= self.px(5) && (p.y - self.cursor.y).abs() <= self.px(5)
        })
    }
    pub fn apply_sample(&mut self, color: u32) {
        // Selection and erasure have no ink of their own. Keep the new color
        // in the shared drawing palette without changing privacy masks.
        if self.options_tool() == Some(Tool::Mosaic)
            || self
                .selected
                .is_some_and(|i| self.history.marks[i].tool == Tool::Mosaic)
        {
            self.color = color;
        } else {
            self.apply_property(false, color);
        }
    }
    pub fn sample_point(&self) -> Point {
        pt(
            self.cursor.x.clamp(0, self.bounds.r - 1),
            self.cursor.y.clamp(0, self.bounds.b - 1),
        )
    }
    pub fn motion(&mut self, p: Point) -> PointerAction {
        self.motion_with(p, Default::default())
    }
    pub fn motion_with(&mut self, p: Point, input: crate::brush::Input) -> PointerAction {
        self.cursor = self.bounds.clamp(p);
        let p = self.cursor;
        match self.drag {
            Some(Drag::New(start)) => self.sel = Area::between(start, p),
            Some(Drag::Resize(i, a)) => self.sel = a.resize(i, p),
            Some(Drag::Move(start, a)) => {
                self.sel = a.moved(pt(p.x - start.x, p.y - start.y), self.bounds)
            }
            Some(Drag::Toolbar(offset)) => self.toolbar = Some(pt(p.x - offset.x, p.y - offset.y)),
            Some(Drag::Anchor(i, start, tip)) => {
                if let Some(old) = &self.original {
                    let m = &mut self.history.marks[i];
                    let origin = if tip { old.end } else { old.start };
                    let q = self
                        .sel
                        .clamp(pt(origin.x + p.x - start.x, origin.y + p.y - start.y));
                    if tip {
                        m.end = q;
                    } else {
                        m.start = q;
                    }
                }
            }
            Some(Drag::Text) => return PointerAction::SelectText(p.x),
            Some(Drag::Mark(i, start, corner, _)) => {
                if let Some(m) = &self.original {
                    let a = m.bounds();
                    let next = if let Some(c) = corner {
                        if m.tool.is_shape() || m.tool == Tool::Number {
                            // The handles are offset from the actual bounds. Preserve the grab offset.
                            let h = a.handles()[c];
                            a.resize(c, pt(h.x + p.x - start.x, h.y + p.y - start.y))
                        } else {
                            a.resize(c, p)
                        }
                    } else {
                        let delta = pt(p.x - start.x, p.y - start.y);
                        let mut next = a;
                        next.l += delta.x;
                        next.r += delta.x;
                        next.t += delta.y;
                        next.b += delta.y;
                        next
                    };
                    self.history.marks[i] = m.transformed(next);
                }
            }
            Some(Drag::Picker) => self.edit_motion(),
            Some(Drag::Diameter(left)) => {
                self.eraser_size = (8. + 56. * (p.x - left) as f32 / self.px(72).max(1) as f32)
                    .round()
                    .clamp(8., 64.) as i32;
            }
            Some(Drag::Flex(left)) => {
                let value = (4. + 12. * (p.x - left) as f32 / self.px(72).max(1) as f32)
                    .round()
                    .clamp(4., 16.) as u8;
                if let Some(i) = self.selected {
                    self.history.marks[i].flex = value;
                } else {
                    self.brush_mut().flex = value;
                }
            }
            Some(Drag::Draw) => {
                if let Some(m) = &mut self.pending {
                    let dest = self.sel.clamp(p);
                    if m.tool.brush() {
                        m.brush_to(dest, input);
                    } else if m.tool == Tool::Number && !self.step_arrow {
                        // Plain dragging places the badge; never leave a latent arrow endpoint.
                        m.start = dest;
                        m.end = dest;
                    } else {
                        m.extend(if m.tool == Tool::Eraser { p } else { dest });
                    }
                }
            }
            None if !self.chosen => return PointerAction::Hover,
            _ => {}
        }
        PointerAction::None
    }
    pub fn delete_selected(&mut self) {
        if let Some(session) = &self.text {
            self.history.marks[session.index].text.clear();
            self.finish_text(true);
            return;
        }
        if let Some(i) = self.selected.take() {
            self.history.delete(i)
        }
    }
    pub fn property(&self, size: bool) -> u32 {
        if let Some(i) = self.selected {
            let m = &self.history.marks[i];
            if size { m.width as u32 } else { m.color }
        } else if size {
            if self.tool.is_some_and(Tool::brush) {
                self.brush_settings().width as u32
            } else if self.tool == Some(Tool::Text) {
                self.font_size as u32
            } else if self.tool.is_some_and(|tool| tool.is_shape()) {
                self.shape_width as u32
            } else {
                self.arrow_width as u32
            }
        } else {
            self.active_color()
        }
    }
    // A preview changes one scalar only. Restore it before recording the final replacement.
    pub fn preview(&mut self, size: bool, value: u32) {
        if let Some(i) = self.selected {
            let m = &mut self.history.marks[i];
            if size {
                m.width = value as i32;
            } else {
                m.color = value;
            }
        } else if self.tool.is_some_and(Tool::brush) {
            if size {
                self.brush_mut().width = value as i32;
            } else {
                self.brush_mut().color = value;
            }
        } else if size {
            if self.tool == Some(Tool::Text) {
                self.font_size = value as i32;
            } else if self.tool.is_some_and(|tool| tool.is_shape()) {
                self.shape_width = value as i32;
            } else {
                self.arrow_width = value as i32;
            }
        } else if self.tool == Some(Tool::Number) {
            self.number_color = value;
        } else {
            self.color = value;
        }
    }
    pub fn apply_property(&mut self, size: bool, value: u32) {
        if self.property(size) == value {
            return;
        }
        if self.typing() {
            self.preview(size, value);
        } else if let Some(i) = self.selected {
            let mut m = self.history.marks[i].clone();
            if size {
                m.width = value as i32;
            } else {
                m.color = value;
            }
            self.history.replace(i, m);
        } else {
            self.preview(size, value);
        }
    }
    pub fn end_edit(&mut self, commit: bool) {
        if let Some(edit) = self.edit.take() {
            let size = edit.field == Field::Size;
            self.preview(size, edit.before);
            if commit && let Some(value) = edit.value() {
                self.apply_property(size, value);
            }
        }
        if matches!(self.drag, Some(Drag::Picker)) {
            self.drag = None;
        }
    }
    pub fn edit_motion(&mut self) {
        let Some(edit) = &mut self.edit else {
            return;
        };
        let unit = |x: i32, n: i32| (x as f32 / (n - 1).max(1) as f32).clamp(0., 1.);
        let p = self.cursor;
        let a = edit.plane();
        match edit.field {
            Field::Plane => {
                edit.hsv.s = unit(p.x - a.l, a.w());
                edit.hsv.v = 1. - unit(p.y - a.t, a.h());
            }
            Field::Hue => edit.hsv.h = unit(p.x - a.l, a.w()),
            _ => return,
        }
        edit.sync();
        let color = edit.hsv.rgb();
        self.preview(false, color);
    }
    pub fn edit_press(&mut self) -> bool {
        let Some(edit) = &mut self.edit else {
            return false;
        };
        let p = self.cursor;
        if edit.field == Field::Size {
            self.end_edit(true);
            return false;
        }
        if edit.original().contains(p) {
            let original = edit.before;
            edit.hsv = Hsv::from_rgb(original);
            edit.sync();
            edit.field = Field::Hex;
            self.preview(false, original);
            return true;
        }
        if edit.plane().contains(p) {
            edit.field = Field::Plane;
        } else if edit.cell(10, 155, 204, 22).contains(p) {
            edit.field = Field::Hue;
        } else {
            if edit.hex_box().contains(p) {
                edit.field = Field::Hex;
                edit.replace = true;
            } else if edit.confirm().contains(p) {
                if edit.value().is_some() {
                    self.end_edit(true);
                }
            } else if !edit.panel.contains(p) || edit.cancel().contains(p) {
                self.end_edit(false);
            }
            return true;
        }
        self.drag = Some(Drag::Picker);
        self.edit_motion();
        true
    }
    pub fn step_width(&mut self, by: i32) {
        let v = (self.property(true) as i32 + by).clamp(1, 24) as u32;
        if let Some(edit) = &mut self.edit {
            if edit.field != Field::Size {
                return;
            }
            edit.text = v.to_string();
            edit.replace = true;
            self.preview(true, v);
        } else {
            self.apply_property(true, v);
        }
    }
    pub fn typing(&self) -> bool {
        self.text.is_some()
    }
    pub fn start_text(&mut self, index: Option<usize>, at: Option<usize>) {
        let before = index.map(|i| self.history.marks[i].clone());
        let i = index.unwrap_or_else(|| {
            let mut mark = Mark::new(Tool::Text, self.cursor, self.color, self.font_size);
            mark.dpi = self.dpi;
            self.history.marks.push(mark);
            self.history.marks.len() - 1
        });
        self.selected = Some(i);
        let m = &self.history.marks[i];
        let caret = at.unwrap_or(m.text.len());
        self.text = Some(TextEdit::new(i, before, caret));
    }
    pub fn finish_text(&mut self, commit: bool) {
        let Some(session) = self.text.take() else {
            return;
        };
        self.selected = None;
        if matches!(self.drag, Some(Drag::Text)) {
            self.drag = None;
        }
        let i = session.index;
        if let Some(old) = session.before {
            let draft = std::mem::replace(&mut self.history.marks[i], old);
            if commit {
                let old = &self.history.marks[i];
                if draft.text.is_empty() {
                    self.history.delete(i);
                } else if (old.color, old.width, &old.text)
                    != (draft.color, draft.width, &draft.text)
                {
                    self.history.replace(i, draft);
                }
            }
        } else {
            let draft = self.history.marks.pop().unwrap();
            if commit && draft.valid() {
                self.font_size = draft.width;
                self.color = draft.color;
                self.history.commit(draft);
            }
        }
    }

    pub fn character(&mut self, c: u16) {
        let Some(edit) = &mut self.text else {
            return;
        };
        if self.edit.is_none() {
            edit.input(&mut self.history.marks[edit.index].text, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_does_not_recolor_privacy_mask() {
        let mut s = State::new(area(0, 0, 300, 100));
        let mark = Mark::new(Tool::Mosaic, pt(4, 4), COLORS[0], 8);
        s.history.marks.push(mark);
        s.selected = Some(0);
        s.apply_sample(0x443322);
        assert_eq!(s.color, 0x443322);
        assert_eq!(s.history.marks[0].color, COLORS[0]);
    }
    #[test]
    fn text_reedit_undo_and_cancel() {
        let mut state = State::new(area(0, 0, 500, 400));
        state.start_text(None, None);
        for unit in "甲🍎".encode_utf16() {
            state.character(unit);
        }
        state.finish_text(true);
        state.start_text(Some(0), None);
        state.character('乙' as u16);
        state.finish_text(false);
        assert_eq!(state.history.marks[0].text, "甲🍎");
        state.start_text(Some(0), None);
        state.delete_selected();
        assert!(state.history.marks.is_empty());
        state.history.undo();
        assert_eq!(state.history.marks[0].text, "甲🍎");
    }
    #[test]
    fn plain_step_drag_and_leader_undo() {
        let mut s = State::new(area(0, 0, 500, 400));
        s.pending = Some(Mark::new(Tool::Number, pt(90, 90), COLORS[0], 2));
        s.drag = Some(Drag::Draw);
        s.motion(pt(220, 180));
        s.finish();
        assert!(!s.history.marks[0].has_leader());
        s.selected = Some(0);
        s.step_mode(true);
        assert!(s.history.marks[0].has_leader());
        s.history.undo();
        assert!(!s.history.marks[0].has_leader());
    }
}
