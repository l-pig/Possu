//! Frozen desktop pointer and native live editing cursors.
use super::*;

// Keep a private copy before the editor replaces the system cursor. Only the
// frozen pointer belongs to the selection. Tool cursors remain live overlays.
pub(super) struct Snapshot {
    icon: HICON,
    point: Point,
    offset: Point,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.icon);
        }
    }
}

impl Snapshot {
    pub(super) unsafe fn capture(origin: Point) -> Option<Self> {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as _,
            ..Default::default()
        };
        if GetCursorInfo(&mut info) == 0 || info.flags != CURSOR_SHOWING {
            return None;
        }
        Self::copy(
            info.hCursor,
            pt(info.ptScreenPos.x - origin.x, info.ptScreenPos.y - origin.y),
        )
    }

    pub(super) unsafe fn copy(cursor: HCURSOR, point: Point) -> Option<Self> {
        let icon = CopyIcon(cursor);
        if icon.is_null() {
            return None;
        }
        let mut snapshot = Self {
            icon,
            point,
            offset: pt(0, 0),
        };
        let mut info = ICONINFO::default();
        if GetIconInfo(icon, &mut info) == 0 {
            return None;
        }
        snapshot.offset = pt(info.xHotspot as i32, info.yHotspot as i32);
        for bitmap in [info.hbmMask, info.hbmColor] {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
        }
        Some(snapshot)
    }

    pub(super) unsafe fn draw(&self, frame: &mut Surface, selection: Area) {
        if !selection.contains(self.point) {
            return;
        }
        let dc = frame.dc;
        let saved = SaveDC(dc);
        if saved == 0 {
            return;
        }
        if IntersectClipRect(dc, selection.l, selection.t, selection.r, selection.b) > 0 {
            DrawIconEx(
                dc,
                self.point.x - self.offset.x,
                self.point.y - self.offset.y,
                self.icon,
                0,
                0,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        RestoreDC(dc, saved);
    }
}

// Order matches scripts/visual/cursor-assets.cjs.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(usize)]
pub(super) enum Kind {
    Aim,
    Pointer,
    Move,
    NwSe,
    NeSw,
    Ns,
    Ew,
    Forbidden,
    Shape,
    Arrow,
    Text,
    Pen,
    Mosaic,
    Stamp,
    Picker,
    Highlighter,
    Eraser,
    Ruler,
    Scroll,
}
use Kind::*;
const COUNT: usize = Scroll as usize + 1;
const SCALES: [u32; 8] = [96, 120, 144, 168, 192, 240, 288, 384];

fn resize(i: usize) -> Kind {
    [NwSe, Ns, NeSw, Ew][i % 4]
}

impl Editor {
    fn drawing_cursor(&self) -> Kind {
        match self.state.tool {
            Some(Tool::Rect | Tool::Oval) => Shape,
            Some(Tool::Arrow) => Arrow,
            Some(Tool::Pen) => Pen,
            Some(Tool::Highlighter) => Highlighter,
            Some(Tool::Eraser) => Eraser,
            Some(Tool::Mosaic) => Mosaic,
            Some(Tool::Number) => Stamp,
            Some(Tool::Text) => Text,
            None => Move,
        }
    }

    pub(super) fn mark_corner(&self, mark: &Mark, bounds: Area) -> Option<usize> {
        let s = &self.state;
        let handles = if s.plain_step() {
            s.shape_handles(s.step_outline(bounds))
        } else if mark.tool.is_shape() {
            s.shape_handles(bounds)
        } else {
            bounds
        }
        .handles();
        (0..8).step_by(2).find(|&j| {
            let h = handles[j];
            (s.cursor.x - h.x).abs() <= s.px(6) && (s.cursor.y - h.y).abs() <= s.px(6)
        })
    }

    pub(super) fn cursor_kind(&self) -> Kind {
        let s = &self.state;
        let p = s.cursor;
        if self.ruler.is_some() && !self.ruler_bar() {
            return if self.on_readout() { Pointer } else { Ruler };
        }
        if self.sampler.is_some() && !self.sampler_bar() {
            return Picker;
        }
        if let Some(drag) = &s.drag {
            return match drag {
                Drag::New(_) => Aim,
                Drag::Resize(i, _) | Drag::Mark(_, _, Some(i), _) => resize(*i),
                Drag::Move(..) | Drag::Toolbar(_) | Drag::Anchor(..) | Drag::Mark(..) => Move,
                Drag::Picker => Picker,
                Drag::Flex(_) | Drag::Diameter(_) => Pointer,
                Drag::Draw => self.drawing_cursor(),
                Drag::Text => Text,
            };
        }
        if !s.chosen {
            let point = screen_point(p, self.origin);
            return if self
                .windows
                .iter()
                .any(|(_, a)| a.contains(pt(point.x, point.y)))
            {
                Pointer
            } else {
                Aim
            };
        }
        if let Some(edit) = &s.edit
            && edit.field != Field::Size
        {
            return if edit.plane().contains(p) || edit.cell(10, 155, 204, 22).contains(p) {
                Picker
            } else if edit.hex_box().contains(p) {
                Text
            } else if edit.confirm().contains(p) && edit.value().is_none() {
                Forbidden
            } else {
                Pointer
            };
        }
        let (bar, opts) = bars(self);
        if bar.contains(p) {
            let x = s.logical(p.x - bar.l);
            return match draw::button(x) {
                _ if x < 26 => Move,
                SCROLL_BUTTON => Scroll,
                UNDO_BUTTON if !s.history.can_undo() && !s.typing() => Forbidden,
                REDO_BUTTON if !s.history.can_redo() => Forbidden,
                _ => Pointer,
            };
        }
        if s.options_tool().is_some() && opts.contains(p) {
            return if self
                .size_box()
                .is_some_and(|a| a.contains(p) && p.x < self.size_divider(a, false))
            {
                Text
            } else {
                Pointer
            };
        }
        if let Some(i) = s.selected {
            let m = &s.history.marks[i];
            let bounds = self.mark_bounds(m);
            let anchors = s.editable().is_some() && (m.tool == Tool::Arrow || m.has_leader());
            if anchors
                && [m.end, m.arrow_start()]
                    .iter()
                    .any(|&q| distance(p, q) <= s.px(8) as f32)
            {
                return Move;
            }
            let popup = draw::quick(
                if m.tool == Tool::Number {
                    m.badge_bounds()
                } else {
                    bounds
                },
                self,
            );
            if popup.contains(p) {
                return if s.editable().is_some()
                    && self.quick_size_box(popup).contains(p)
                    && p.x < self.size_divider(popup, true)
                {
                    Text
                } else {
                    Pointer
                };
            }
            if s.typing() {
                return if draw::text_box(bounds, s.dpi).contains(p) {
                    Text
                } else {
                    Pointer
                };
            }
            if !anchors && let Some(i) = self.mark_corner(m, bounds) {
                return resize(i);
            }
        }
        if let Some(i) = s.handle() {
            return resize(i);
        }
        // Clicking outside starts a new selection, even with a drawing tool active.
        if !s.sel.contains(p) {
            return Aim;
        }
        self.drawing_cursor()
    }
}

fn resource(index: usize) -> &'static [u8] {
    let mut bytes = &include_bytes!("../../../../assets/capture-cursors.bin")[..];
    for i in 0..=index {
        let n = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let (item, tail) = bytes[4..].split_at(n);
        if i == index {
            return item;
        }
        bytes = tail;
    }
    unreachable!()
}

unsafe fn load(index: usize) -> HCURSOR {
    let item = resource(index);
    CreateIconFromResourceEx(item.as_ptr(), item.len() as u32, 0, 0x30000, 0, 0, 0)
}

// The capture process owns one window. Restore its class before switching to pin mode.
pub(super) struct Cursors {
    hwnd: HWND,
    cache: [HCURSOR; COUNT * SCALES.len()],
    active: HCURSOR,
    monitor: HMONITOR,
    scale: usize,
}
impl Cursors {
    pub(super) fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            cache: [null_mut(); COUNT * SCALES.len()],
            active: null_mut(),
            monitor: null_mut(),
            scale: 0,
        }
    }
    pub(super) unsafe fn update(&mut self, e: &Editor) {
        self.set(e, e.cursor_kind());
    }
    pub(super) unsafe fn set(&mut self, e: &Editor, kind: Kind) {
        let monitor = MonitorFromPoint(
            screen_point(e.state.cursor, e.origin),
            MONITOR_DEFAULTTONEAREST,
        );
        if self.monitor != monitor {
            self.monitor = monitor;
            let (mut dpi, mut y) = (0, 0);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) != 0 {
                dpi = e.state.dpi as u32;
            }
            self.scale = SCALES
                .iter()
                .enumerate()
                .min_by_key(|(_, v)| v.abs_diff(dpi))
                .unwrap()
                .0;
        }
        let index = self.scale * COUNT + kind as usize;
        let handle = &mut self.cache[index];
        if handle.is_null() {
            *handle = load(index);
        }
        let next = if handle.is_null() {
            LoadCursorW(null_mut(), IDC_CROSS)
        } else {
            *handle
        };
        if self.active != next {
            SetClassLongPtrW(self.hwnd, GCLP_HCURSOR, next as _);
            self.active = next;
        }
        SetCursor(next);
    }
}
impl Drop for Cursors {
    fn drop(&mut self) {
        unsafe {
            let default = LoadCursorW(null_mut(), IDC_ARROW);
            SetClassLongPtrW(self.hwnd, GCLP_HCURSOR, default as _);
            SetCursor(default);
            for h in self.cache {
                if !h.is_null() {
                    DestroyCursor(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_resources() {
        let hotspots = [
            (16, 16),
            (6, 4),
            (16, 16),
            (16, 16),
            (16, 16),
            (16, 16),
            (16, 16),
            (16, 16),
            (9, 9),
            (9, 9),
            (15, 16),
            (4, 28),
            (16, 16),
            (9, 9),
            (5, 27),
            (5, 27),
            (6, 25),
            (10, 10),
            (6, 4),
        ];
        for (scale, dpi) in SCALES.into_iter().enumerate() {
            for (i, (x, y)) in hotspots.into_iter().enumerate() {
                unsafe {
                    let h = load(scale * COUNT + i);
                    assert!(!h.is_null(), "cursor {i} @ {dpi}, error {}", GetLastError());
                    let mut info = ICONINFO::default();
                    assert_ne!(GetIconInfo(h, &mut info), 0);
                    let mut bmp = BITMAP::default();
                    GetObjectW(
                        info.hbmColor,
                        size_of::<BITMAP>() as _,
                        (&mut bmp as *mut BITMAP).cast(),
                    );
                    DeleteObject(info.hbmColor);
                    DeleteObject(info.hbmMask);
                    DestroyCursor(h);
                    assert_eq!(info.fIcon, 0);
                    assert_eq!(
                        (bmp.bmWidth, bmp.bmHeight),
                        (dpi as i32 / 2, dpi as i32 / 2)
                    );
                    let px = |v: u32| ((8 + v) * dpi + 48) / 96;
                    assert_eq!(
                        (info.xHotspot, info.yHotspot),
                        (px(x), px(y)),
                        "cursor {i} @ {dpi}"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "Windows native cursor rendering fixture"]
    fn stitch_cursors() {
        for (scale, zoom) in [(0, 1), (4, 2)] {
            unsafe {
                let n = 48 * zoom;
                let mut out = Surface::new(n * 4, n * 5).unwrap();
                out.pixels().fill(0xffffff);
                for i in 0..COUNT {
                    let h = load(scale * COUNT + i);
                    assert!(!h.is_null());
                    assert_ne!(
                        DrawIconEx(
                            out.dc,
                            i as i32 % 4 * n,
                            i as i32 / 4 * n,
                            h,
                            0,
                            0,
                            0,
                            null_mut(),
                            DI_NORMAL
                        ),
                        0
                    );
                    DestroyCursor(h);
                }
                GdiFlush();
                out.encode(
                    std::fs::File::create(format!("../../target/capture-cursor-{zoom}-client.png"))
                        .unwrap(),
                )
                .unwrap();
            }
        }
    }
}
