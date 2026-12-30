//! Scale into the visible part of a canvas. Never allocate a full zoomed image.
use crate::{
    model::{Area, Point},
    raster::Canvas,
};

fn axis(coord: i32, src: usize, dst: i32) -> (usize, usize, u32) {
    let pos =
        ((2 * i64::from(coord) + 1) * 128 * src as i64 / i64::from(dst) - 128).max(0) as usize;
    (pos >> 8, ((pos >> 8) + 1).min(src - 1), (pos & 255) as u32)
}
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let one = |mask| ((a & mask) * (256 - t) + (b & mask) * t) >> 8 & mask;
    one(0xff00ff) | one(0xff00)
}
pub fn fit(src: &[u32], size: (i32, i32), dst: &mut impl Canvas, rect: Area, clip: Area) -> bool {
    let (sw, sh) = size;
    let (dw, dh) = dst.dimensions();
    if sw <= 0
        || sh <= 0
        || dw <= 0
        || dh <= 0
        || rect.r <= rect.l
        || rect.b <= rect.t
        || (sw as usize).checked_mul(sh as usize) != Some(src.len())
    {
        return false;
    }
    let (w, h) = (rect.w(), rect.h());
    let l = clip.l.max(rect.l).max(0);
    let r = clip.r.min(rect.r).min(dw);
    let t = clip.t.max(rect.t).max(0);
    let b = clip.b.min(rect.b).min(dh);
    let pixels = dst.pixels();
    if l >= r || t >= b || (dw as usize).checked_mul(dh as usize) != Some(pixels.len()) {
        return false;
    }
    let stride = sw as usize;
    let cols: Vec<_> = (l..r).map(|x| axis(x - rect.l, stride, w)).collect();
    for y in t..b {
        let offset = y as usize * dw as usize + l as usize;
        let row = &mut pixels[offset..offset + cols.len()];
        if w == sw && h == sh {
            let start = (y - rect.t) as usize * stride + (l - rect.l) as usize;
            row.copy_from_slice(&src[start..start + cols.len()]);
            continue;
        }
        let (a, b, fy) = axis(y - rect.t, sh as usize, h);
        let top = &src[a * stride..];
        let bottom = &src[b * stride..];
        for (pixel, &(x, z, fx)) in row.iter_mut().zip(&cols) {
            *pixel = mix(mix(top[x], top[z], fx), mix(bottom[x], bottom[z], fx), fy);
        }
    }
    true
}

/// Nearest-neighbour cells keep the exact sampled RGB value at every zoom.
pub fn magnify(
    src: &[u32],
    size: (i32, i32),
    center: Point,
    dst: &mut impl Canvas,
    rect: Area,
    inset: i32,
    radius: i32,
) {
    let (sw, sh) = size;
    let (w, h) = dst.dimensions();
    let dst = dst.pixels();
    if w <= 0
        || h <= 0
        || sw <= 0
        || sh <= 0
        || (sw as usize).checked_mul(sh as usize) != Some(src.len())
        || (w as usize).checked_mul(h as usize) != Some(dst.len())
    {
        return;
    }
    let left = rect.l + inset;
    let right = rect.r - inset;
    let top = rect.t + inset;
    for y in top.max(0)..rect.b.min(h) {
        let sy = center.y - 6 + (y - rect.t) * 12 / rect.h();
        if !(0..sh).contains(&sy) {
            continue;
        }
        let dy = (top + radius - y).max(0);
        for x in left.max(0)..right.min(w) {
            let dx = (left + radius - x).max(x - right + 1 + radius).max(0);
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let sx = center.x - 6 + (x - rect.l) * 12 / rect.w();
            if (0..sw).contains(&sx) {
                dst[y as usize * w as usize + x as usize] =
                    src[sy as usize * sw as usize + sx as usize];
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::pt, properties::area};
    struct Buffer([u32; 16]);
    impl Canvas for Buffer {
        fn dimensions(&self) -> (i32, i32) {
            (4, 4)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    #[test]
    fn cropped_preview_preserves_neighbors() {
        let mut b = Buffer([99; 16]);
        let source = [1, 2, 3, 4, 5, 6, 7, 8];
        assert!(fit(
            &source,
            (2, 4),
            &mut b,
            area(1, -1, 2, 4),
            area(1, 0, 2, 2)
        ));
        assert_eq!(&b.0[..12], &[99, 3, 4, 99, 99, 5, 6, 99, 99, 99, 99, 99]);
        assert!(fit(
            &[0, 0xffffff],
            (2, 1),
            &mut b,
            area(0, 0, 4, 4),
            area(0, 0, 4, 4)
        ));
        assert_eq!(&b.0[..4], &[0, 0x3f3f3f, 0xbfbfbf, 0xffffff]);
        magnify(&[42], (1, 1), pt(0, 0), &mut b, area(-4, -4, 12, 12), 0, 0);
        assert_eq!(b.0[10], 42);
        assert_eq!(b.0[9], 0x3f3f3f);
    }
}
