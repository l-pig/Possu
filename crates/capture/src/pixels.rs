//! Pixel operations on top-down RGB canvases. No window or graphics context required.
use crate::{
    model::{Area, Point},
    raster::Canvas,
};

/// A checked view over a single tightly packed image.
pub struct Image<'a> {
    pixels: &'a mut [u32],
    width: usize,
    height: usize,
}
impl<'a> Image<'a> {
    pub fn of(canvas: &'a mut impl Canvas) -> Option<Self> {
        let (w, h) = canvas.dimensions();
        if w <= 0 || h <= 0 {
            return None;
        }
        let (width, height) = (w as usize, h as usize);
        let pixels = canvas.pixels();
        (width.checked_mul(height)? == pixels.len()).then_some(Self {
            pixels,
            width,
            height,
        })
    }

    pub fn sample(&self, point: Point) -> Option<u32> {
        let (x, y) = (point.x as usize, point.y as usize);
        (x < self.width && y < self.height).then(|| self.pixels[y * self.width + x] & 0xffffff)
    }

    /// Precompute the 45% scrim once, independently of the selection.
    pub fn dimmed(&self) -> Option<Vec<u32>> {
        let mut dim = Vec::new();
        dim.try_reserve_exact(self.pixels.len()).ok()?;
        dim.extend(self.pixels.iter().map(|p| {
            let mix = |ch: u32, b: u32| ((ch * 141) >> 8) + (b * 115 + 127) / 255;
            (mix((p >> 16) & 255, 15) << 16) | (mix((p >> 8) & 255, 23) << 8) | mix(p & 255, 42)
        }));
        Some(dim)
    }

    fn rows(&self, a: Area) -> Option<impl DoubleEndedIterator<Item = &[u32]>> {
        if a.l < 0
            || a.t < 0
            || a.r <= a.l
            || a.b <= a.t
            || a.r as usize > self.width
            || a.b as usize > self.height
        {
            return None;
        }
        Some(
            self.pixels[a.t as usize * self.width..a.b as usize * self.width]
                .chunks_exact(self.width)
                .map(move |row| &row[a.l as usize..a.r as usize]),
        )
    }

    /// Reject invalid rectangles before modifying any destination pixels.
    pub fn copy_to(&self, a: Area, dst: &mut Self, at: Point) -> bool {
        let Some(rows) = self.rows(a) else {
            return false;
        };
        let (x, y) = (at.x as usize, at.y as usize);
        let (w, h) = (a.w() as usize, a.h() as usize);
        if x >= dst.width || y >= dst.height || w > dst.width - x || h > dst.height - y {
            return false;
        }
        if self.width == w && dst.width == w {
            let start = a.t as usize * w;
            dst.pixels[y * w..(y + h) * w].copy_from_slice(&self.pixels[start..start + h * w]);
        } else {
            for (src, row) in rows.zip(dst.pixels[y * dst.width..].chunks_exact_mut(dst.width)) {
                row[x..x + w].copy_from_slice(src);
            }
        }
        true
    }

    /// CF_DIB uses a 40-byte bitmap info header and positive-height bottom-up BGRX rows.
    /// Crop while encoding, so a separate selection-sized graphics surface isn't needed.
    pub fn dib(&self, a: Area) -> Option<Vec<u8>> {
        let rows = self.rows(a)?;
        let size = (a.w() as usize)
            .checked_mul(a.h() as usize)?
            .checked_mul(4)?
            .checked_add(40)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).ok()?;
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&a.w().to_le_bytes());
        bytes.extend_from_slice(&a.h().to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.resize(40, 0);
        for row in rows.rev() {
            #[cfg(target_endian = "little")]
            bytes.extend_from_slice(bytemuck::cast_slice(row));
            #[cfg(target_endian = "big")]
            for p in row {
                bytes.extend_from_slice(&p.to_le_bytes());
            }
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::pt, properties::area};
    #[test]
    fn clipboard_bitmap_is_bottom_up() {
        let mut pixels = [1, 0xff0000, 0x00ff00, 2, 0x0000ff, 0xffffff];
        let img = Image {
            pixels: &mut pixels,
            width: 3,
            height: 2,
        };
        let dib = img.dib(area(1, 0, 2, 2)).unwrap();
        assert_eq!(dib.len(), 56);
        assert_eq!(
            &dib[..16],
            &[40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 32, 0]
        );
        assert!(dib[16..40].iter().all(|&b| b == 0));
        assert_eq!(
            &dib[40..],
            &[255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0]
        );
        assert!(img.dib(area(2, 1, 2, 1)).is_none());
        assert!(img.dib(area(0, 0, 0, 0)).is_none());
    }
    #[test]
    fn copy_and_sample_stay_within_rows() {
        let mut pixels = [0xff123456, 2, 3, 4, 5, 6];
        let img = Image {
            pixels: &mut pixels,
            width: 3,
            height: 2,
        };
        assert_eq!(img.sample(pt(0, 0)), Some(0x123456));
        assert_eq!(img.sample(pt(3, 0)), None);
        assert_eq!(img.sample(pt(-1, 1)), None);
        let mut out = [0; 9];
        let mut dst = Image {
            pixels: &mut out,
            width: 3,
            height: 3,
        };
        assert!(!img.copy_to(area(0, 0, 3, 2), &mut dst, pt(1, 1)));
        assert!(img.copy_to(area(1, 0, 2, 2), &mut dst, pt(1, 1)));
        assert_eq!(dst.pixels, &[0, 0, 0, 0, 2, 3, 0, 5, 6]);
        assert!(img.copy_to(area(0, 0, 3, 2), &mut dst, pt(0, 1)));
        assert_eq!(&dst.pixels[3..], img.pixels);
    }
}
