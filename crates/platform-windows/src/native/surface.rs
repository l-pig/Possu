use super::*;
use possu_capture::pixels::Image;
use std::io::Write;
#[cfg(test)]
use winsafe::guard::{DeleteDCGuard, DeleteObjectGuard};
#[cfg(test)]
use winsafe::prelude::Handle;

pub struct Surface {
    pub w: i32,
    pub h: i32,
    storage: Storage,
}
enum Storage {
    Pixels(Vec<u32>),
    #[cfg(test)]
    Native(Dib),
}
#[cfg(test)]
struct Dib {
    dc: DeleteDCGuard,
    old: winsafe::HBITMAP,
    _bitmap: DeleteObjectGuard<winsafe::HBITMAP>,
    data: *mut u32,
}
impl possu_capture::raster::Canvas for Surface {
    fn dimensions(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    fn pixels(&mut self) -> &mut [u32] {
        Surface::pixels(self)
    }
}
#[cfg(test)]
impl Drop for Dib {
    fn drop(&mut self) {
        // Leave the original bitmap selected. The DC and owned DIB are
        // released in field order after this, even if restoration fails.
        if let Ok(mut selected) = self.dc.SelectObject(&self.old) {
            let _ = selected.leak();
        }
    }
}
impl Surface {
    pub fn software(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 100_000_000 {
            return None;
        }
        let len = (w * h) as usize;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(len).ok()?;
        pixels.resize(len, 0);
        Some(Self {
            w,
            h,
            storage: Storage::Pixels(pixels),
        })
    }
    #[cfg(test)]
    pub fn dc(&self) -> HDC {
        match &self.storage {
            Storage::Native(d) => d.dc.ptr(),
            Storage::Pixels(_) => null_mut(),
        }
    }
    #[cfg(test)]
    pub fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 100_000_000 {
            return None;
        }
        unsafe {
            let dc = winsafe::HDC::NULL.CreateCompatibleDC().ok()?;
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
            let bitmap =
                CreateDIBSection(dc.ptr(), &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            let bitmap = DeleteObjectGuard::new(winsafe::HBITMAP::from_ptr(bitmap));
            if pixels.is_null() {
                return None;
            }
            // The selection must live across calls to dc(), until Dib::drop.
            let old = dc.SelectObject(&*bitmap).ok()?.leak();
            let storage = Storage::Native(Dib {
                dc,
                old,
                _bitmap: bitmap,
                data: pixels.cast(),
            });
            Some(Self { w, h, storage })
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
    pub fn rgb(&self) -> &[u32] {
        match &self.storage {
            Storage::Pixels(v) => v,
            #[cfg(test)]
            Storage::Native(d) => unsafe {
                // Drain queued writes to the top-down DIB before borrowing it.
                let _ = winsafe::GdiFlush();
                std::slice::from_raw_parts(d.data, (self.w * self.h) as usize)
            },
        }
    }
    pub fn scale_into(&self, dst: &mut Surface, rect: Area, clip: Area) -> bool {
        possu_capture::scale::fit(self.rgb(), (self.w, self.h), dst, rect, clip)
    }
    pub fn pixels(&mut self) -> &mut [u32] {
        match &mut self.storage {
            Storage::Pixels(v) => v,
            #[cfg(test)]
            Storage::Native(d) => unsafe {
                // Drain queued writes to the top-down DIB before borrowing it.
                let _ = winsafe::GdiFlush();
                std::slice::from_raw_parts_mut(d.data, (self.w * self.h) as usize)
            },
        }
    }
    pub fn save(&mut self) -> Option<bool> {
        let dest = match crate::popup::ask(crate::popup::Request::Png) {
            Ok(dest) => dest?,
            Err(_) => return Some(false),
        };
        Some(dest.write(|file| Ok(self.encode(file)?)).is_ok())
    }
    pub fn encode(&mut self, out: impl Write) -> Result<(), png::EncodingError> {
        possu_capture::encode_png(self, out)
    }

    pub fn clipboard(&mut self, selection: Area) -> bool {
        let Some(rgba) = Image::of(self).and_then(|frame| frame.rgba(selection)) else {
            return false;
        };
        possu_clipboard::copy_rgba(selection.w() as u32, selection.h() as u32, rgba).is_ok()
    }
}
pub use possu_clipboard::read_text as clipboard_text;
pub fn copy_rgb(rgb: u32) -> bool {
    crate::clipboard::copy(&format!("#{rgb:06X}")).is_ok()
}
