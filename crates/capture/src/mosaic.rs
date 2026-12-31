//! Rectangle and freehand mosaics share their coverage with OCR redaction.
use crate::{model::*, raster::Canvas};
use std::collections::HashMap;

pub fn diameter(width: i32) -> i32 {
    match width {
        2 => 16,
        4 => 28,
        _ => 44,
    }
}

impl Mark {
    fn mosaic_radius(&self) -> i32 {
        (diameter(self.width) * self.dpi + 96) / 192
    }
    pub(crate) fn mosaic_bounds(&self) -> Area {
        let r = self.mosaic_radius();
        let mut a = Area::between(self.start, self.start);
        for p in &self.path {
            a.l = a.l.min(p.x);
            a.t = a.t.min(p.y);
            a.r = a.r.max(p.x);
            a.b = a.b.max(p.y);
        }
        Area {
            l: a.l - r,
            t: a.t - r,
            r: a.r + r,
            b: a.b + r,
        }
    }
    pub(crate) fn mosaic_hit(&self, p: Point) -> bool {
        let r = self.mosaic_radius() as f32;
        distance(self.start, p) <= r
            || self.path.windows(2).any(|pair| {
                let a = zeno::Vector::from((pair[0].x, pair[0].y));
                let d = zeno::Vector::from((pair[1].x, pair[1].y)) - a;
                let v = zeno::Vector::from((p.x, p.y)) - a;
                (v - d * (v.dot(d) / d.dot(d).max(1.)).clamp(0., 1.)).length() <= r
            })
    }
}

fn average(pixels: &[u32], stride: usize, a: Area) -> u32 {
    let (mut red, mut green, mut blue) = (0, 0, 0);
    for y in a.t..a.b {
        let row = y as usize * stride;
        for v in &pixels[row + a.l as usize..row + a.r as usize] {
            red += (v >> 16) & 255;
            green += (v >> 8) & 255;
            blue += v & 255;
        }
    }
    let n = (a.w() * a.h()) as u32;
    ((red / n) << 16) | ((green / n) << 8) | (blue / n)
}

pub fn draw(frame: &mut impl Canvas, sel: Area, m: &Mark) {
    paint(frame, sel, m, false)
}
pub fn redact(frame: &mut impl Canvas, sel: Area, m: &Mark) {
    paint(frame, sel, m, true)
}

fn paint(frame: &mut impl Canvas, sel: Area, m: &Mark, redact: bool) {
    if m.mosaic_brush {
        Preview::default().paint(frame, sel, m, redact, pt(0, 0));
        return;
    }
    let a = Area::between(m.start, m.end);
    let stride = frame.dimensions().0 as usize;
    let pixels = frame.pixels();
    let step = 8 + 2 * ((m.width * m.dpi + 48) / 96);
    for y in (a.t.max(sel.t)..a.b.min(sel.b)).step_by(step as usize) {
        for x in (a.l.max(sel.l)..a.r.min(sel.r)).step_by(step as usize) {
            let tile = Area {
                l: x,
                t: y,
                r: (x + step).min(a.r).min(sel.r),
                b: (y + step).min(a.b).min(sel.b),
            };
            let color = if redact {
                0xffffff
            } else {
                average(pixels, stride, tile)
            };
            for j in y..tile.b {
                let row = j as usize * stride;
                pixels[row + x as usize..row + tile.r as usize].fill(color);
            }
        }
    }
}

// Cache each tile before touching its first pixel. Repeated passes over a tile
// during the same gesture must never resample partially obscured pixels.
#[derive(Default)]
pub struct Preview {
    count: usize,
    tiles: HashMap<(i32, i32), u32>,
}
impl Preview {
    /// Append to a clean crop without selection handles or the cursor.
    pub fn append_crop(
        &mut self,
        frame: &mut impl Canvas,
        origin: Point,
        m: &Mark,
    ) -> Option<Area> {
        let (w, h) = frame.dimensions();
        let old = m.path[self.count.saturating_sub(1)];
        let mut dirty = self.paint(
            frame,
            Area {
                l: 0,
                t: 0,
                r: w,
                b: h,
            },
            m,
            false,
            origin,
        )?;
        // The live ring moves with the tip. Restore the previous ring from
        // the clean crop and include the new ring's outline in the damage.
        let pad = m.mosaic_radius() + (m.dpi + 95) / 96 + 2;
        for p in [old, m.end] {
            dirty.l = dirty.l.min(p.x - origin.x - pad).max(0);
            dirty.t = dirty.t.min(p.y - origin.y - pad).max(0);
            dirty.r = dirty.r.max(p.x - origin.x + pad).min(w);
            dirty.b = dirty.b.max(p.y - origin.y + pad).min(h);
        }
        Some(dirty)
    }
    fn paint(
        &mut self,
        frame: &mut impl Canvas,
        sel: Area,
        m: &Mark,
        redact: bool,
        origin: Point,
    ) -> Option<Area> {
        let stride = frame.dimensions().0 as usize;
        let pixels = frame.pixels();
        let step = ((2 * m.width + 2) * m.dpi + 48) / 96;
        let r = m.mosaic_radius();
        let mut dirty = Area {
            l: sel.r,
            t: sel.b,
            r: sel.l,
            b: sel.t,
        };
        let mut stamp = |p: Point| {
            let p = pt(p.x - origin.x, p.y - origin.y);
            for y in (p.y - r).max(sel.t)..(p.y + r).min(sel.b) {
                let dy = (y - p.y) as f32 + 0.5;
                let half = ((r * r) as f32 - dy * dy).sqrt().round() as i32;
                let mut x = (p.x - half).max(sel.l);
                let end = (p.x + half).min(sel.r);
                if x >= end {
                    continue;
                }
                dirty.l = dirty.l.min(x);
                dirty.t = dirty.t.min(y);
                dirty.r = dirty.r.max(end);
                dirty.b = dirty.b.max(y + 1);
                let row = y as usize * stride;
                let top = y - (y - sel.t) % step;
                while x < end {
                    let left = x - (x - sel.l) % step;
                    let right = (left + step).min(sel.r);
                    let color = if redact {
                        0xffffff
                    } else {
                        *self.tiles.entry((left, top)).or_insert_with(|| {
                            average(
                                pixels,
                                stride,
                                Area {
                                    l: left,
                                    t: top,
                                    r: right,
                                    b: (top + step).min(sel.b),
                                },
                            )
                        })
                    };
                    let next = right.min(end);
                    pixels[row + x as usize..row + next as usize].fill(color);
                    x = next;
                }
            }
        };
        if self.count == 0 {
            stamp(m.start);
        }
        for pair in m.path[self.count.saturating_sub(1)..].windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let n = (distance(a, b) * 2. / r as f32).ceil() as i32;
            for i in 1..=n {
                let t = i as f32 / n as f32;
                stamp(pt(
                    a.x + ((b.x - a.x) as f32 * t).round() as i32,
                    a.y + ((b.y - a.y) as f32 * t).round() as i32,
                ));
            }
        }
        self.count = m.path.len();
        (dirty.l < dirty.r).then_some(dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::area;
    #[derive(Clone)]
    struct Buffer(i32, Vec<u32>);
    impl Canvas for Buffer {
        fn dimensions(&self) -> (i32, i32) {
            (self.0, self.1.len() as i32 / self.0)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.1
        }
    }
    #[test]
    fn dot_and_sparse_path_clip_and_redact_only_covered_pixels() {
        let sel = area(9, 7, 140, 90);
        for dpi in [96, 144, 192] {
            for width in [2, 4, 6] {
                let mut m = Mark::new(Tool::Mosaic, pt(9, 7), 0, width);
                m.dpi = dpi;
                m.mosaic_brush = true;
                assert!(m.valid());
                let mut buf = Buffer(160, vec![0; 160 * 100]);
                redact(&mut buf, sel, &m);
                assert_eq!(buf.1[7 * 160 + 9], 0xffffff);
                assert_eq!(buf.1[7 * 160 + 8], 0);
                m.extend(pt(148, 7));
                m.extend(pt(148, 96));
                redact(&mut buf, sel, &m);
                for y in 0..100 {
                    for x in 0..160 {
                        let p = pt(x, y);
                        let masked = buf.1[(y * 160 + x) as usize] != 0;
                        if !sel.contains(p) {
                            assert!(!masked);
                        } else if y == 7 || x == 148 {
                            assert!(masked);
                        }
                    }
                }
                assert!(!m.hit(pt(30, 90)));
                assert!(m.hit(pt(100, 8)));
                assert_eq!(buf.1[90 * 160 + 30], 0);
                let mut a = m.bounds();
                a.t += 30;
                a.b += 30;
                let moved = m.transformed(a);
                assert!(moved.hit(pt(100, 37)));
            }
        }
    }

    #[test]
    fn incremental_crop_matches_export_including_overlaps() {
        let sel = area(7, 3, 80, 61);
        let src = Buffer(100, (0..7000).map(|i| i * 791 % 0xffffff).collect());
        let crop = |b: &Buffer| {
            Buffer(
                80,
                b.1.as_chunks::<100>()
                    .0
                    .iter()
                    .skip(3)
                    .take(61)
                    .flat_map(|row| row[7..87].iter().copied())
                    .collect(),
            )
        };
        let mut live = crop(&src);
        let mut preview = Preview::default();
        let mut m = Mark::new(Tool::Mosaic, pt(12, 10), 0, 4);
        m.mosaic_brush = true;
        for p in [m.start, pt(83, 60), pt(30, 30), pt(40, 5), pt(7, 63)] {
            m.extend(p);
            preview.append_crop(&mut live, pt(7, 3), &m).unwrap();
            let mut full = src.clone();
            draw(&mut full, sel, &m);
            assert!(live.1 == crop(&full).1);
            assert_eq!(live.1[0], average(&src.1, 100, area(7, 3, 10, 10)));
        }
    }
}
