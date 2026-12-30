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

    pub fn rows(&self, a: Area) -> Option<impl DoubleEndedIterator<Item = &[u32]>> {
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

    /// Crop top-down RGB pixels for image consumers. The fourth byte of
    /// a desktop pixel is padding, not an opacity channel.
    pub fn rgba(&self, a: Area) -> Option<Vec<u8>> {
        let rows = self.rows(a)?;
        let len = (a.w() as usize)
            .checked_mul(a.h() as usize)?
            .checked_mul(4)?;
        let mut result = Vec::new();
        result.try_reserve_exact(len).ok()?;
        for pixel in rows.flatten() {
            let [b, g, r, _] = pixel.to_le_bytes();
            result.extend_from_slice(&[r, g, b, 255]);
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::pt, properties::area};
    #[test]
    fn clipboard_crop_is_top_down_opaque_rgba() {
        let mut pixels = [1, 0xff0000, 0x00ff00, 2, 0x0000ff, 0xffffff];
        let img = Image {
            pixels: &mut pixels,
            width: 3,
            height: 2,
        };
        assert_eq!(
            img.rgba(area(1, 0, 2, 2)).unwrap(),
            [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255
            ]
        );
        assert!(img.rgba(area(2, 1, 2, 1)).is_none());
        assert!(img.rgba(area(0, 0, 0, 0)).is_none());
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
