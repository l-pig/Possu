use super::*;
use possu_capture::color::Hsv;

pub(super) use possu_capture::properties::{Edit, Field, parse_hex};
impl Editor {
    pub(super) fn begin_edit(&mut self, size: bool) {
        let before = self.state.property(size);
        let opts = bars(self).1;
        let screen = self.monitor_at(pt(opts.r - 1, opts.t));
        let d = |n| self.state.px(n);
        let w = d(Edit::WIDTH)
            .min(screen.w())
            .min(screen.h() * Edit::WIDTH / Edit::HEIGHT);
        let h = (w * Edit::HEIGHT + Edit::WIDTH / 2) / Edit::WIDTH;
        let y = (opts.b - d(4) - h).clamp(screen.t, (screen.b - h).max(screen.t));
        let bar = bars(self).0;
        let target = self.state.selected.map(|i| {
            let mark = &self.state.history.marks[i];
            let mut a = self.mark_bounds(mark);
            if mark.has_leader() || mark.tool == Tool::Arrow {
                for p in mark.arrow_path() {
                    a.l = a.l.min(p.x);
                    a.r = a.r.max(p.x);
                    a.t = a.t.min(p.y);
                    a.b = a.b.max(p.y);
                }
            }
            let pad = d(16);
            area(a.l - pad, a.t - pad, a.w() + pad * 2, a.h() + pad * 2)
        });
        let candidates = [
            (opts.r + d(12), y),
            (opts.l - w - d(12), y),
            (opts.r - w, opts.t - h - d(12)),
            (opts.r - w, bar.b + d(12)),
            (screen.l, screen.t),
            (screen.r - w, screen.t),
            (screen.l, screen.b - h),
            (screen.r - w, screen.b - h),
        ];
        let panel = candidates
            .into_iter()
            .map(|(x, y)| {
                area(
                    x.clamp(screen.l, (screen.r - w).max(screen.l)),
                    y.clamp(screen.t, (screen.b - h).max(screen.t)),
                    w,
                    h,
                )
            })
            .min_by_key(|p| {
                let intersects = |a: Area| p.l < a.r && p.r > a.l && p.t < a.b && p.b > a.t;
                4 * intersects(bar) as i32
                    + 4 * intersects(opts) as i32
                    + 2 * target.is_some_and(intersects) as i32
                    + intersects(self.state.sel) as i32
            })
            .unwrap();
        self.state.edit = Some(Edit {
            field: if size { Field::Size } else { Field::Hex },
            before,
            text: if size {
                before.to_string()
            } else {
                format!("{before:06X}")
            },
            replace: true,
            hsv: Hsv::from_rgb(before),
            panel,
        });
    }
    pub(super) fn over_width_control(&self) -> bool {
        self.size_box()
            .is_some_and(|a| a.contains(self.state.cursor))
            || self.state.editable().is_some_and(|i| {
                let m = &self.state.history.marks[i];
                let a = if m.tool == Tool::Number {
                    m.badge_bounds()
                } else {
                    self.mark_bounds(m)
                };
                self.quick_size_box(draw::quick(a, self))
                    .contains(self.state.cursor)
            })
    }

    pub(super) fn quick_size_box(&self, popup: Area) -> Area {
        if self.state.plain_step() {
            return area(
                popup.l + self.state.px(108),
                popup.t + self.state.px(6),
                self.state.px(53),
                self.state.px(24),
            );
        }
        let shape = self
            .state
            .options_tool()
            .is_some_and(|tool| tool.is_shape());
        let text = self.state.options_tool() == Some(Tool::Text);
        area(
            popup.l + self.state.px(if shape || text { 42 } else { 74 }),
            popup.t + self.state.px(if text { 4 } else { 6 }),
            self.state.px(if text {
                61
            } else if shape {
                53
            } else {
                54
            }),
            self.state.px(24),
        )
    }

    pub(super) fn size_divider(&self, origin: Area, compact: bool) -> i32 {
        // Round the popup offset once so 125% scaling preserves the hit boundary.
        origin.l
            + self.state.px(if !compact {
                50
            } else if self.state.plain_step() {
                141
            } else if self.state.options_tool() == Some(Tool::Text) {
                83
            } else if self
                .state
                .options_tool()
                .is_some_and(|tool| tool.is_shape())
            {
                75
            } else {
                108
            })
    }

    pub(super) fn size_box(&self) -> Option<Area> {
        let tool = self.state.options_tool()?;
        if !tool.numeric_width() {
            return None;
        }
        let a = bars(self).1;
        Some(area(
            a.l + self.state.px(draw::option_width_extra(self, tool) + 11),
            a.t + self.state.px(2),
            self.state.px(75),
            self.state.px(28),
        ))
    }
    pub(super) fn edit_key(&mut self, k: KeyCode) {
        let edit = self.state.edit.as_mut().unwrap();
        let size = edit.field == Field::Size;
        if k == KeyCode::Escape {
            self.state.end_edit(false);
            return;
        }
        if k == KeyCode::Enter || (size && k == KeyCode::Tab) {
            if size || edit.value().is_some() {
                self.state.end_edit(true);
            }
            return;
        }
        if k == KeyCode::Tab {
            edit.field = match edit.field {
                Field::Hex => Field::Plane,
                Field::Plane => Field::Hue,
                _ => Field::Hex,
            };
            edit.replace = true;
            return;
        }
        if self.ctrl {
            match k {
                KeyCode::KeyA => edit.replace = true,
                KeyCode::KeyC if !size => {
                    if let Some(c) = edit.value() {
                        surface::copy_rgb(c);
                    }
                }
                KeyCode::KeyV if !size => {
                    if let Some(c) = surface::clipboard_text(9).and_then(|t| parse_hex(&t)) {
                        edit.hsv = Hsv::from_rgb(c);
                        edit.sync();
                        self.state.preview(false, c);
                    }
                }
                _ => (),
            }
            return;
        }
        if matches!(
            k,
            KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight
        ) {
            let dir = if k == KeyCode::ArrowUp || k == KeyCode::ArrowRight {
                1
            } else {
                -1
            };
            if size {
                if matches!(k, KeyCode::ArrowUp | KeyCode::ArrowDown) {
                    self.state
                        .step_width(dir * if self.input.shift { 2 } else { 1 });
                }
                return;
            }
            let d = dir as f32;
            if edit.field == Field::Hue {
                edit.hsv.h = (edit.hsv.h + d / 360.).clamp(0., 1.);
            } else if k == KeyCode::ArrowLeft || k == KeyCode::ArrowRight {
                edit.hsv.s = (edit.hsv.s + d / 255.).clamp(0., 1.);
            } else {
                edit.hsv.v = (edit.hsv.v + d / 255.).clamp(0., 1.);
            }
            edit.sync();
        } else {
            let ch = match k {
                KeyCode::Digit3 if !size && self.input.shift => return,
                KeyCode::Backspace | KeyCode::Delete => None,
                _ => match possu_capture::keyboard::property_char(k, size) {
                    Some(c) => Some(c),
                    None => return,
                },
            };
            if edit.replace {
                edit.text.clear();
                edit.replace = false;
            }
            if let Some(c) = ch {
                if edit.text.len() < if size { 4 } else { 6 } {
                    edit.text.push(c);
                }
            } else {
                edit.text.pop();
            }
        }
        if let Some(value) = edit.value() {
            if !size {
                edit.hsv = Hsv::from_rgb(value);
            }
            self.state.preview(size, value);
        }
    }
}
