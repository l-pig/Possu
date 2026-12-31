//! Read-only OCR selection. All byte offsets refer to the original clipboard text.
use super::*;
use possu_capture::{
    overlay::{Button, Input},
    raster::lettering::{CaptionRow, wrap_caption},
    text::TextEdit,
};

pub(in crate::native) struct Results {
    text: String,
    rows: Vec<CaptionRow>,
    title: String,
    timing: String,
    first: usize,
    selection: TextEdit,
    dragging: bool,
    crop: Area,
    masks: Vec<(Area, i32, Vec<Point>)>,
}

fn timing_label(elapsed: Duration) -> String {
    let ms = elapsed.as_millis();
    match ms {
        0 => "耗时 < 1 ms".into(),
        1..1000 => format!("耗时 {ms} ms"),
        1000..10_000 => format!("耗时 {}.{:02} 秒", ms / 1000, ms % 1000 / 10),
        10_000..60_000 => format!("耗时 {}.{} 秒", ms / 1000, ms % 1000 / 100),
        60_000..6_000_000 => format!("耗时 {} 分 {} 秒", ms / 60_000, ms / 1000 % 60),
        _ => "耗时 > 99 分钟".into(),
    }
}

fn masks(e: &Editor) -> impl Iterator<Item = (Area, i32, &[Point])> + '_ {
    e.state
        .history
        .marks
        .iter()
        .filter(|m| m.tool == Tool::Mosaic)
        .map(|m| {
            if m.mosaic_brush {
                (m.bounds(), m.width, m.path.as_slice())
            } else {
                (Area::between(m.start, m.end), 0, &[][..])
            }
        })
}

// Stitch T226 logical dimensions, shared by text measurement, painting and hit testing.
const WIDTH: i32 = 400;
const MAX_HEIGHT: i32 = 320;
const INSET: i32 = 17; // panel padding plus border
const TEXT_INSET: i32 = 15;
const FONT: i32 = 14;
const LINE: i32 = 24;

struct Layout {
    panel: Area,
    copy: Area,
    body: Area,
    origin: Point,
    height: i32,
    visible: usize,
}

impl Results {
    pub(in crate::native) fn new(e: &Editor, text: String, elapsed: Duration) -> Self {
        let rows = wrap_caption(
            &text,
            e.state.px(FONT),
            e.state.px(WIDTH) - 2 * (e.state.px(INSET) + e.state.px(TEXT_INSET)),
        );
        Self {
            title: format!("识别结果 · {} 行", text.lines().count()),
            timing: timing_label(elapsed),
            text,
            rows,
            first: 0,
            selection: TextEdit::new(0, None, 0),
            dragging: false,
            crop: e.state.sel,
            masks: masks(e).map(|(a, w, p)| (a, w, p.to_vec())).collect(),
        }
    }

    pub(in crate::native) fn stale(&self, e: &Editor) -> bool {
        self.crop != e.state.sel
            || e.ruler.is_some()
            || e.sampler.is_some()
            || matches!(
                e.state.drag,
                Some(Drag::New(_) | Drag::Move(..) | Drag::Resize(..))
            )
            || e.state
                .pending
                .as_ref()
                .is_some_and(|m| m.tool == Tool::Mosaic)
            || masks(e).ne(self.masks.iter().map(|(a, w, p)| (*a, *w, p.as_slice())))
    }

    fn layout(&self, e: &Editor) -> Layout {
        let d = |v| e.state.px(v);
        let s = e.monitor();
        let a = e.state.sel;
        let w = d(WIDTH);
        let left = if a.r + d(12) + w <= s.r - d(24) {
            a.r + d(12)
        } else if a.l - d(12) - w >= s.l {
            a.l - d(12) - w
        } else {
            s.r - d(24) - w
        };
        let (bar, opts) = bars(e);
        let mut top = s.t + d(8);
        let mut bottom = s.b - d(8);
        if left < bar.r && left + w > bar.l {
            let (t, b) = if e.state.options_tool().is_some() {
                (bar.t.min(opts.t), bar.b.max(opts.b))
            } else {
                (bar.t, bar.b)
            };
            if t - top >= bottom - b {
                bottom = t - d(16)
            } else {
                top = b + d(16)
            }
        }
        let height = d(LINE);
        let header = d(INSET) + d(30) + d(12);
        let footer = d(12) + d(27) + d(INSET);
        // Cap the whole panel, including the fixed header and footer.
        let available = ((bottom - top).min(d(MAX_HEIGHT)) - header - footer).min(d(216));
        let padding = 2 * d(13);
        let visible = self
            .rows
            .len()
            .min(((available - padding) / height).max(1) as usize);
        let body_height = if visible < self.rows.len() {
            available.max(height + padding)
        } else {
            (visible as i32 * height + padding).max(d(96).min(available))
        };
        let h = header + body_height + footer;
        let y = ((a.t + a.b - h) / 2).clamp(top, (bottom - h).max(top));
        let panel = area(left, y, w, h);
        let copy = area(panel.r - d(INSET) - d(95), y + d(INSET), d(95), d(30));
        let body = area(left + d(INSET), y + header, w - 2 * d(INSET), body_height);
        Layout {
            panel,
            copy,
            body,
            origin: pt(body.l + d(TEXT_INSET), body.t + d(13)),
            height,
            visible,
        }
    }

    fn offset(&self, l: &Layout, p: Point) -> usize {
        let i = ((p.y - l.origin.y) / l.height).clamp(0, l.visible as i32 - 1) as usize;
        let row = &self.rows[self.first + i];
        row.bytes.start + row.metrics.nearest(p.x - l.origin.x)
    }

    pub(in crate::native) fn cursor(&self, e: &Editor) -> Option<cursor::Kind> {
        let l = self.layout(e);
        let p = e.state.cursor;
        if self.dragging || l.body.contains(p) {
            Some(cursor::Kind::Text)
        } else if l.panel.contains(p) {
            Some(cursor::Kind::Pointer)
        } else {
            None
        }
    }

    fn scroll(&mut self, l: &Layout, by: isize) {
        self.first = self
            .first
            .saturating_add_signed(by)
            .min(self.rows.len() - l.visible);
    }

    fn input(
        &mut self,
        e: &mut Editor,
        input: &Input,
        copy: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> bool {
        let l = self.layout(e);
        let range = self.selection.range();
        match *input {
            Input::Key(KeyCode::Escape, _) if !range.is_empty() || self.dragging => {
                self.dragging = false;
                self.selection.pointer(&self.text, 0, false, false);
            }
            Input::Key(KeyCode::KeyC, _) if e.ctrl && !range.is_empty() => {
                e.ocr = Status::Notice(if copy(&self.text[range]).is_ok() {
                    "已复制选中文字"
                } else {
                    "剪贴板不可用，请重试"
                });
            }
            Input::Wheel(delta) if l.panel.contains(e.state.cursor) => {
                self.scroll(&l, -(delta as isize) * 3)
            }
            Input::Pointer(Button::Cancel, ..) => {
                self.dragging = false;
                return false;
            }
            Input::Pointer(button, p, ..) if e.state.drag.is_none() => {
                let inside = l.panel.contains(p);
                if matches!(button, Button::Down | Button::Double | Button::Right) {
                    self.selection.pointer(&self.text, 0, false, false);
                    self.dragging = false;
                }
                if !inside && !self.dragging {
                    return false;
                }
                e.state.cursor = p;
                match button {
                    Button::Down | Button::Double if l.copy.contains(p) => {
                        e.ocr = if copy(&self.text).is_ok() {
                            Status::CopiedAll
                        } else {
                            Status::Notice("剪贴板不可用，请重试")
                        };
                    }
                    Button::Down | Button::Double if l.body.contains(p) => {
                        self.selection.pointer(
                            &self.text,
                            self.offset(&l, p),
                            false,
                            button == Button::Double,
                        );
                        self.dragging = button == Button::Down;
                    }
                    Button::Move | Button::Up if self.dragging => {
                        if p.y < l.body.t {
                            self.scroll(&l, -1)
                        } else if p.y >= l.body.b {
                            self.scroll(&l, 1)
                        }
                        self.selection
                            .pointer(&self.text, self.offset(&l, p), true, false);
                        self.dragging = button != Button::Up;
                    }
                    _ => {}
                }
            }
            _ => return false,
        }
        true
    }

    pub(in crate::native) fn draw(&mut self, e: &mut Editor) {
        let l = self.layout(e);
        self.scroll(&l, 0);
        let d = |v| e.state.px(v);
        let a = l.panel;
        let button_font = (25 * e.state.dpi + 96) / 192;
        let f = &mut e.frame;
        let u = d(1);
        draw::layer_shadow(f, a, d(20), d(25) / 2, d(5), 26., 0);
        draw::layer_shadow(f, a, d(8), d(5), d(6), 26., 0);
        raster::translucent_panel(f, a, d(14), 0xffffff, 242);
        raster::shape(f, a, d(14), 0xe5d3d8, u, None);
        let title = raster::Caption::bold(&self.title, d(14));
        let timing = raster::Caption::regular(&self.timing, d(12));
        let y = a.t + d(32);
        let x = l.body.l;
        let width = title.width();
        title.draw(f, a, pt(x + width / 2, y), 0x191c1e);
        let badge = area(
            x + width + d(8),
            y - d(11),
            timing.width() + 2 * d(8),
            d(22),
        );
        raster::rounded(f, badge, d(6), 0xf1f5f9, 0, 0xf1f5f9);
        timing.draw(f, badge, pt(badge.l + badge.w() / 2, y), 0x64748b);
        let b = l.copy;
        let fill = if b.contains(e.state.cursor) {
            raster::blend(0xffffff, 0xff7eb6, 230)
        } else {
            0xff7eb6
        };
        raster::rounded(f, b, d(8), fill, 0, fill);
        if matches!(e.ocr, Status::CopiedAll) {
            draw::label(f, b, "✓ 已复制", button_font, 0x3e0022);
        } else {
            draw::symbol(
                f,
                possu_core::asset_text!("assets/material/content_copy.svg"),
                pt(b.l + d(20), b.t + d(15)),
                d(15),
                0x3e0022,
            );
            draw::label(
                f,
                area(b.l + d(33), b.t, d(50), b.h()),
                "复制全部",
                button_font,
                0x3e0022,
            );
        }
        raster::rounded(f, l.body, d(8), 0xe2e8f0, u, 0xf8fafc);
        let range = self.selection.range();
        for (i, row) in self
            .rows
            .iter()
            .skip(self.first)
            .take(l.visible)
            .enumerate()
        {
            let y = l.origin.y + i as i32 * l.height;
            let start = range.start.max(row.bytes.start);
            let end = range.end.min(row.bytes.end);
            if start < end {
                let x = |pos| l.origin.x + row.metrics.x(pos - row.bytes.start);
                raster::rounded(
                    f,
                    area(
                        x(start) - d(2),
                        y + d(2),
                        x(end) - x(start) + d(4),
                        l.height - d(4),
                    ),
                    d(2),
                    0,
                    0,
                    raster::blend(0xf8fafc, 0xff7eb6, 89),
                );
            }
            raster::caption(
                f,
                l.body,
                pt(l.origin.x + row.metrics.bounds.w() / 2, y + l.height / 2),
                &self.text[row.bytes.clone()],
                d(FONT),
                false,
                0x191c1e,
            );
        }
        if self.rows.len() > l.visible {
            let track = l.body.h() - d(10);
            let h = (track * l.visible as i32 / self.rows.len() as i32).max(d(12));
            let offset = (track - h) * self.first as i32 / (self.rows.len() - l.visible) as i32;
            raster::rounded(
                f,
                area(l.body.r - d(5), l.body.t + d(5) + offset, d(3), h),
                u,
                0,
                0,
                0xdac0c7,
            );
        }
        let y = a.b - d(26);
        raster::shape(
            f,
            area(l.body.l, l.body.b + d(12), l.body.w(), u),
            0,
            0xede0e3,
            u,
            Some(0xede0e3),
        );
        draw::symbol(
            f,
            possu_core::asset_text!("assets/material/shield.svg"),
            pt(a.l + d(25), y),
            d(15),
            0x887178,
        );
        draw::label(
            f,
            area(a.l + d(36), y - d(9), d(108), d(18)),
            "已自动排除打码区域",
            d(12),
            0x554248,
        );
        draw::label(
            f,
            area(a.r - d(125), y - d(9), d(108), d(18)),
            "划词后 Ctrl+C 复制",
            d(12),
            0x887178,
        );
    }
}

pub(in crate::native) fn handle(e: &mut Editor, input: &Input) -> bool {
    let Some(mut results) = e.results.take() else {
        return false;
    };
    // Dismiss on the dimmed desktop without replacing the capture.
    if let Input::Pointer(Button::Down, p, ..) = *input {
        let (bar, opts) = bars(e);
        let a = e.state.sel;
        let margin = e.state.px(6);
        if e.state.drag.is_none()
            && e.state.edit.is_none()
            && !e.state.typing()
            && !results.layout(e).panel.contains(p)
            && !area(
                a.l - margin,
                a.t - margin,
                a.w() + 2 * margin,
                a.h() + 2 * margin,
            )
            .contains(p)
            && !bar.contains(p)
            && !opts.contains(p)
            && e.state.selected.is_none()
        {
            e.ocr = Status::Idle;
            return true;
        }
    }
    let handled = results.input(e, input, crate::clipboard::copy);
    e.results = Some(results);
    handled
}

#[cfg(test)]
impl Results {
    pub(in crate::native) fn second_line_suffix(&self, e: &Editor) -> (Point, Point) {
        let l = self.layout(e);
        let row = &self.rows[1];
        let at = |i| pt(l.origin.x + row.metrics.x(i), l.origin.y + l.height * 3 / 2);
        (at(row.bytes.len() - 3), at(row.bytes.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing_units_and_limits() {
        for (ms, label) in [
            (0, "< 1 ms"),
            (1, "1 ms"),
            (999, "999 ms"),
            (1000, "1.00 秒"),
            (1420, "1.42 秒"),
            (9999, "9.99 秒"),
            (10_000, "10.0 秒"),
            (59_999, "59.9 秒"),
            (60_000, "1 分 0 秒"),
            (74_000, "1 分 14 秒"),
            (5_999_999, "99 分 59 秒"),
            (6_000_000, "> 99 分钟"),
        ] {
            assert_eq!(
                timing_label(Duration::from_millis(ms)),
                format!("耗时 {label}")
            );
        }
    }

    #[test]
    fn panel_copy_and_escape() {
        let mut e = crate::native::tests::sample();
        let text = "文字识别\r\nHello 123";
        let mut r = Results::new(&e, text.into(), Duration::from_millis(342));
        let (a, b) = r.second_line_suffix(&e);
        for (button, p) in [(Button::Down, b), (Button::Move, a), (Button::Up, a)] {
            assert!(r.input(&mut e, &Input::Pointer(button, p, None, 0), |_| panic!()));
        }
        e.ctrl = true;
        let key = Input::Key(KeyCode::KeyC, false);
        assert!(r.input(&mut e, &key, |s| {
            assert_eq!(s, "123");
            Ok(())
        }));
        assert!(r.input(&mut e, &Input::Key(KeyCode::Escape, false), |_| panic!()));
        assert!(!r.input(&mut e, &key, |_| panic!()));
        let button = r.layout(&e).copy;
        assert!(r.input(
            &mut e,
            &Input::Pointer(Button::Down, pt(button.l + 5, button.t + 5), None, 0),
            |s| {
                assert_eq!(s, text);
                Ok(())
            }
        ));
        assert!(matches!(e.ocr, Status::CopiedAll));
        assert_eq!(e.state.history.marks.len(), 4);
    }

    #[test]
    fn enlarged_panel_wraps_and_tracks_text_at_each_scale() {
        let mut e = crate::native::tests::sample();
        for dpi in [96, 120, 144, 192] {
            e.state.dpi = dpi;
            let d = |v: i32| (v * dpi + 48) / 96;
            e.state.bounds = area(0, 0, d(1280), d(1024));
            e.state.sel = area(d(220), d(180), d(840), d(520));
            let r = Results::new(
                &e,
                "文字识别\r\nHello 123".into(),
                Duration::from_millis(342),
            );
            let l = r.layout(&e);
            assert_eq!(l.panel.w(), d(400));
            let title = raster::Caption::bold("识别结果 · 999 行", d(14));
            let timing = raster::Caption::regular("耗时 99 分 59 秒", d(12));
            assert!(l.body.l + title.width() + 3 * d(8) + timing.width() < l.copy.l);
            assert_eq!(l.body.h(), d(96));
            assert_eq!(l.height, d(24));
            let (start, end) = r.second_line_suffix(&e);
            assert_eq!(&r.text[r.offset(&l, start)..r.offset(&l, end)], "123");
            for y in [0, 440, 900] {
                e.state.toolbar = Some(pt(d(380), d(y)));
                let mut long = Results::new(
                    &e,
                    "长文本与数字 123 ".repeat(80),
                    Duration::from_millis(342),
                );
                let l = long.layout(&e);
                assert!(l.panel.h() <= d(320) && l.panel.h() < l.panel.w());
                assert!(l.visible < long.rows.len());
                long.scroll(&l, isize::MAX);
                assert_eq!(long.first + l.visible, long.rows.len());
                assert_eq!(
                    long.offset(&l, pt(l.body.r - 1, l.body.b - 1)),
                    long.text.len()
                );
                assert!(l.panel.t >= 0 && l.panel.b <= e.state.bounds.b);
                assert!(l.panel.l >= 0 && l.panel.r <= e.state.bounds.r);
                assert!(l.copy.b < l.body.t);
                assert!(
                    long.rows
                        .iter()
                        .all(|row| l.origin.x + row.metrics.bounds.w() < l.body.r)
                );
                let (bar, opts) = bars(&e);
                for a in [bar, opts] {
                    assert!(
                        l.panel.b <= a.t
                            || l.panel.t >= a.b
                            || l.panel.r <= a.l
                            || l.panel.l >= a.r
                    );
                }
            }
            e.state.toolbar = None;
        }
    }

    #[test]
    fn panel_scroll_and_redaction() {
        let mut e = crate::native::tests::sample();
        let mut r = Results::new(&e, "测试长行".repeat(160), Duration::from_millis(342));
        assert!(r.rows.len() > 10);
        e.state.cursor = r.layout(&e).origin;
        assert!(r.input(&mut e, &Input::Wheel(-1), |_| panic!()));
        assert_eq!(r.first, 3);
        assert!(!r.stale(&e));
        e.state.history.undo();
        assert!(!r.stale(&e));
        e.state.history.undo();
        assert!(r.stale(&e));
    }
}
