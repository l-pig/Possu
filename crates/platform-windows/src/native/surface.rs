use super::*;
use clipboard_win::{
    Clipboard,
    formats::{CF_DIB, CF_UNICODETEXT},
    raw,
};
use possu_capture::pixels::Image;
use std::{ffi::OsString, io::Write, os::windows::ffi::OsStringExt};
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub struct Surface {
    pub dc: HDC,
    old: HGDIOBJ,
    bitmap: HBITMAP,
    data: *mut u32,
    pub w: i32,
    pub h: i32,
}
impl possu_capture::raster::Canvas for Surface {
    fn dimensions(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    fn pixels(&mut self) -> &mut [u32] {
        Surface::pixels(self)
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl Surface {
    pub fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 100_000_000 {
            return None;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            let surface = Self {
                dc,
                old,
                bitmap,
                data: pixels.cast(),
                w,
                h,
            };
            (!old.is_null()).then_some(surface)
        }
    }
    pub fn copy(&mut self, src: &mut Self, area: Area, x: i32, y: i32) -> bool {
        let (Some(from), Some(mut to)) = (Image::of(src), Image::of(self)) else {
            return false;
        };
        from.copy_to(area, &mut to, pt(x, y))
    }
    pub fn sample(&mut self, p: Point) -> Option<u32> {
        Image::of(self)?.sample(p)
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        // This DIB belongs to the calling UI thread. Drain queued GDI writes first.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.data, (self.w * self.h) as usize)
        }
    }
    pub fn save(&mut self, hwnd: HWND) -> Option<bool> {
        let mut name = [0u16; 32768];
        let default = wide("Possu.png");
        name[..default.len()].copy_from_slice(&default);
        let filter = wide("PNG (*.png)\0*.png\0");
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as _,
            hwndOwner: hwnd,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: name.as_mut_ptr(),
            nMaxFile: name.len() as _,
            lpstrDefExt: windows_sys::w!("png"),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
            return if unsafe { CommDlgExtendedError() } == 0 {
                None
            } else {
                Some(false)
            };
        }
        let path = OsString::from_wide(&name[..name.iter().position(|v| *v == 0)?]);
        let mut bytes = Vec::new();
        Some(self.encode(&mut bytes).is_ok() && std::fs::write(path, bytes).is_ok())
    }
    pub fn encode(&mut self, out: impl Write) -> Result<(), png::EncodingError> {
        possu_capture::encode_png(self, out)
    }

    pub fn clipboard(&mut self, hwnd: HWND, selection: Area) -> bool {
        let Some(bytes) = Image::of(self).and_then(|frame| frame.dib(selection)) else {
            return false;
        };
        // Hold the system clipboard only while publishing the prepared selection.
        let Ok(_clipboard) = Clipboard::new_attempts_for(hwnd, 10) else {
            return false;
        };
        raw::set(CF_DIB, &bytes).is_ok()
    }
}

// The clipboard can contain an entire document. Copy at most one extra UTF-16 unit
// so an overlong string never becomes a valid truncated hex color or text draft.
pub fn clipboard_text(limit: usize) -> Option<String> {
    let mut bytes = vec![0; limit.checked_add(1)?.checked_mul(2)?];
    let count = {
        let _clipboard = Clipboard::new_attempts(10).ok()?;
        raw::get(CF_UNICODETEXT, &mut bytes).ok()?
    };
    decode_text(&bytes[..count])
}
fn decode_text(bytes: &[u8]) -> Option<String> {
    let mut text = String::new();
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    for decoded in char::decode_utf16(units) {
        let c = decoded.ok()?;
        if c == '\0' {
            return Some(text);
        }
        text.push(c);
    }
    None
}
pub fn copy_rgb(rgb: u32) -> bool {
    crate::clipboard::copy(&format!("#{rgb:06X}")).is_ok()
}

#[test]
fn bounded_unicode_clipboard() {
    let bytes: Vec<_> = "图🍎\0tail"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(decode_text(&bytes[..8]).as_deref(), Some("图🍎"));
    assert_eq!(decode_text(&bytes).as_deref(), Some("图🍎"));
    assert_eq!(decode_text(&bytes[..7]), None);
    assert_eq!(decode_text(&[0, 0xd8, 0, 0]), None);
}
