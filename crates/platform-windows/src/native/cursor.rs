//! Desktop pointer acquisition, editor cursor assets and scroll-window cursors.
use super::*;

use possu_capture::raster::PointerImage;

use winsafe::{co, guard::DeleteObjectGuard, prelude::Handle};

pub(super) fn capture(origin: Point) -> Option<PointerImage> {
    let mut info = winsafe::CURSORINFO::default();
    winsafe::GetCursorInfo(&mut info).ok()?;
    if info.flags != co::CURSOR::SHOWING {
        return None;
    }
    let pos = info.ptScreenPost;
    let point = pt(pos.x.checked_sub(origin.x)?, pos.y.checked_sub(origin.y)?);
    // The shared cursor is borrowed only while copying its icon data.
    unsafe { copy(info.hCursor.ptr(), point) }
}

fn read_bitmap(bitmap: &winsafe::HBITMAP, w: i32, h: i32) -> Option<Vec<[u8; 4]>> {
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 100_000_000 {
        return None;
    }
    let dc = winsafe::HDC::NULL.CreateCompatibleDC().ok()?;
    let mut info = winsafe::BITMAPINFO::default();
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = co::BI::RGB;
    let mut pixels = vec![[0; 4]; (w * h) as usize];
    // Top-down 32-bit rows need no padding. The bitmap is never selected into a DC.
    let lines = unsafe {
        dc.GetDIBits(
            bitmap,
            0,
            h as u32,
            Some(pixels.as_flattened_mut()),
            &mut info,
            co::DIB::RGB_COLORS,
        )
    }
    .ok()?;
    (lines == h).then_some(pixels)
}

pub(super) unsafe fn copy(cursor: *mut std::ffi::c_void, point: Point) -> Option<PointerImage> {
    let info = winsafe::HICON::from_ptr(cursor).GetIconInfo().ok()?;
    let mask = DeleteObjectGuard::new(info.hbmMask);
    let color = DeleteObjectGuard::new(info.hbmColor);
    let (w, pixels) = if color.ptr().is_null() {
        // Monochrome pointers stack the AND and XOR planes vertically.
        let bmp = mask.GetObject().ok()?;
        if bmp.bmHeight % 2 != 0 {
            return None;
        }
        let data = read_bitmap(&mask, bmp.bmWidth, bmp.bmHeight)?;
        let (and, xor) = data.split_at(data.len() / 2);
        (bmp.bmWidth, masked_pixels(and, xor))
    } else {
        let bmp = color.GetObject().ok()?;
        let (w, h) = (bmp.bmWidth, bmp.bmHeight);
        let data = read_bitmap(&color, w, h)?;
        let pixels = if bmp.bmBitsPixel == 32 && data.iter().any(|p| p[3] != 0) {
            data.iter()
                .map(|p| {
                    // Match the truncation used for translucent cursor edges.
                    let channel = |v: u8| u32::from(v) * u32::from(p[3]) / 255;
                    let black = channel(p[0]) | channel(p[1]) << 8 | channel(p[2]) << 16;
                    (black, black + (255 - u32::from(p[3])) * 0x010101)
                })
                .collect()
        } else {
            masked_pixels(&read_bitmap(&mask, w, h)?, &data)
        };
        (w, pixels)
    };
    PointerImage::new(
        point,
        pt(
            point.x.checked_sub(info.xHotspot.try_into().ok()?)?,
            point.y.checked_sub(info.yHotspot.try_into().ok()?)?,
        ),
        w,
        pixels,
    )
}

fn masked_pixels(and: &[[u8; 4]], xor: &[[u8; 4]]) -> Vec<(u32, u32)> {
    let rgb = |p: &[u8]| u32::from_le_bytes([p[0], p[1], p[2], 0]);
    and.iter()
        .zip(xor.iter())
        .map(|(a, x)| (rgb(x), rgb(a) ^ rgb(x)))
        .collect()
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
        if let Some(kind) = self.results.as_ref().and_then(|r| r.cursor(self)) {
            return kind;
        }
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
            return if self.snap_window(p).is_some() {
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
    let mut bytes = possu_core::asset!("assets/capture-cursors.bin");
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

pub(super) fn asset(e: &Editor) -> (usize, &'static [u8]) {
    for_kind(e, e.cursor_kind())
}
pub(super) fn for_kind(e: &Editor, kind: Kind) -> (usize, &'static [u8]) {
    let dpi = nearest(&e.monitors, e.state.cursor).map_or(e.state.dpi, |m| m.dpi) as u32;
    let scale = SCALES
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(dpi))
        .unwrap()
        .0;
    let index = scale * COUNT + kind as usize;
    (index, resource(index))
}
#[cfg(test)]
unsafe fn load(index: usize) -> HCURSOR {
    let item = resource(index);
    CreateIconFromResourceEx(item.as_ptr(), item.len() as u32, 0, 0x30000, 0, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_matches_native_rendering() {
        unsafe {
            let check = |cursor: HCURSOR| {
                let mut icon = ICONINFO::default();
                assert_ne!(GetIconInfo(cursor, &mut icon), 0);
                DeleteObject(icon.hbmMask);
                DeleteObject(icon.hbmColor);
                let pointer = copy(cursor, pt(icon.xHotspot as i32, icon.yHotspot as i32)).unwrap();
                let n = 192;
                let mut expected = Surface::new(n, n).unwrap();
                let mut actual = Surface::software(n, n).unwrap();
                for bg in [0, 0xffffff] {
                    expected.pixels().fill(bg);
                    actual.pixels().fill(bg);
                    assert_ne!(
                        DrawIconEx(expected.dc(), 0, 0, cursor, 0, 0, 0, null_mut(), DI_NORMAL),
                        0
                    );
                    pointer.draw(&mut actual, area(0, 0, n, n));
                    for (i, (&got, &want)) in actual.rgb().iter().zip(expected.rgb()).enumerate() {
                        assert_eq!(
                            got,
                            want & 0xffffff,
                            "pixel {i} on {bg:x}, got {got:x} expected {want:x}"
                        );
                    }
                }
            };
            for id in [IDC_ARROW, IDC_IBEAM, IDC_HAND, IDC_CROSS, IDC_SIZEALL] {
                check(LoadCursorW(null_mut(), id));
            }
            for i in 0..COUNT * SCALES.len() {
                let cursor = load(i);
                check(cursor);
                DestroyCursor(cursor);
            }
        }
    }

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
                            out.dc(),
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
