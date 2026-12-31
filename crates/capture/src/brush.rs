//! L-Pig pressure curves and brush stamps. All input distances are logical pixels.
use crate::{model::*, raster::Canvas};
mod mouse;

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub time_ms: u32,
    pub pressure: Option<f32>,
    pub shift: bool,
}
#[derive(Clone, Copy, Default)]
pub struct Sample {
    input: Input,
    speed: Option<f32>,
}
#[derive(Clone, Copy)]
pub struct Settings {
    pub color: u32,
    pub width: i32,
    pub flex: u8,
}
impl Tool {
    pub fn brush(self) -> bool {
        matches!(self, Self::Pen | Self::Highlighter)
    }
    pub fn palette(self) -> [u32; 4] {
        if self == Self::Highlighter {
            [0xfacc15, 0xff9ec7, 0x4ade80, 0x38bdf8]
        } else {
            [0x1e1b2e, 0xec4899, 0xe11d48, 0x2563eb]
        }
    }
    pub fn defaults(self) -> Settings {
        Settings {
            color: self.palette()[0],
            width: 4,
            flex: 10,
        }
    }
}
#[derive(Default)]
struct Progress {
    mouse: mouse::Filter,
    count: usize,
    pressure: f32,
    alpha: f32,
    prev: [f32; 3],
    before: [f32; 3],
}

impl Mark {
    pub fn start_brush(&mut self, input: Input, flex: u8) {
        self.flex = flex;
        self.samples = vec![Sample { input, speed: None }];
    }
    pub fn brush_to(&mut self, mut dest: Point, input: Input) {
        if self.samples.is_empty() {
            self.start_brush(Input::default(), self.flex);
        }
        let prev = self.samples.last().unwrap().input;
        let dt = input.time_ms.wrapping_sub(prev.time_ms).max(1);
        let speed = distance(self.end, dest) * 96. / self.dpi as f32 / dt as f32;
        if self.tool == Tool::Highlighter && input.shift {
            dest.y = self.start.y;
        }
        if self.end == dest {
            return;
        }
        self.samples.push(Sample {
            input,
            speed: Some(speed),
        });
        self.path.push(dest);
        self.end = dest;
    }

    fn limits(&self) -> (f32, f32) {
        let i = (self.width / 2 - 1).clamp(0, 2) as usize;
        if self.tool == Tool::Highlighter {
            [(12., 20.), (16., 28.), (22., 38.)][i]
        } else {
            [(1., 5.5), (1.6, 11.), (2.4, 17.5)][i]
        }
    }

    fn stamps(&self, state: &mut Progress, mut stamp: impl FnMut(f32, f32, f32, bool)) -> f32 {
        if self.tool == Tool::Pen
            && self.samples.len() == self.path.len()
            && self
                .samples
                .first()
                .is_some_and(|s| s.input.pressure.is_none())
        {
            mouse::stamps(self, state, stamp);
            return 1.;
        }
        let marker = self.tool == Tool::Highlighter;
        let (lo, hi) = self.limits();
        let scale = self.dpi as f32 / 96.;
        let Progress {
            count,
            mut pressure,
            mut alpha,
            mut prev,
            mut before,
            ..
        } = *state;
        if count == 0 {
            pressure = if marker { 0.45 } else { 0.35 };
            alpha = 1.;
        }
        for (i, pt) in self.path.iter().enumerate().skip(count) {
            let sample = self.samples.get(i).copied().unwrap_or_default();
            pressure = sample.pressure(marker, self.flex, pressure);
            let w = lo
                + (hi - lo)
                    * if marker {
                        pressure
                    } else {
                        pressure.powf(1.25)
                    };
            if marker {
                let a = 0.22 + 0.34 * pressure;
                alpha = if i == 0 { a } else { alpha * 0.75 + a * 0.25 };
            }
            let cur = [pt.x as f32, pt.y as f32, w * scale];
            if i == 0 {
                stamp(cur[0], cur[1], cur[2], false);
            } else {
                let mid = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
                let (start, end) = if marker || i == 1 {
                    (prev, cur)
                } else {
                    (mid(before, prev), mid(prev, cur))
                };
                let span = (end[0] - start[0]).hypot(end[1] - start[1]);
                // Avoid gaps on hairline flicks when Windows coalesces pointer updates.
                let steps = if marker {
                    (span / (2. * scale)).ceil().max(1.) as usize
                } else {
                    let max_delta = |p: [f32; 3]| 2. * (p[0] - prev[0]).hypot(p[1] - prev[1]);
                    let spacing = start[2].min(end[2]).min(prev[2]).min(2. * scale);
                    (max_delta(start).max(max_delta(end)) / spacing)
                        .ceil()
                        .max(4.) as usize
                };
                for j in 0..=steps {
                    let t = j as f32 / steps as f32;
                    let v = 1. - t;
                    let interp = |k: usize| {
                        if marker {
                            v * start[k] + t * end[k]
                        } else {
                            v * v * start[k] + 2. * v * t * prev[k] + t * t * end[k]
                        }
                    };
                    stamp(interp(0), interp(1), interp(2), false);
                }
                // Finish the final half-segment so a fast flick reaches the release point.
                if !marker && i >= 2 && i + 1 == self.path.len() {
                    let n = (end[0] - cur[0]).hypot(end[1] - cur[1]).ceil().max(1.) as usize;
                    for j in 1..=n {
                        let t = j as f32 / n as f32;
                        let at = |k: usize| end[k] + t * (cur[k] - end[k]);
                        stamp(at(0), at(1), at(2), true);
                    }
                }
            }
            before = prev;
            prev = cur;
        }
        *state = Progress {
            count: self.path.len(),
            mouse: Default::default(),
            pressure,
            alpha,
            prev,
            before,
        };
        alpha
    }
    pub fn brush_hit(&self, p: Point) -> bool {
        let mut hit = false;
        let scale = self.dpi as f32 / 96.;
        self.stamps(&mut Progress::default(), |x, y, w, _| {
            if !hit {
                hit = stamp_distance(self.tool, x - p.x as f32, y - p.y as f32, w, scale)
                    <= 3. * scale;
            }
        });
        hit
    }
}
impl Sample {
    fn pressure(self, marker: bool, flex: u8, prev: f32) -> f32 {
        let gain = flex as f32 / 10.;
        if let Some(p) = self.input.pressure.filter(|p| *p > 0.) {
            return (p * gain).clamp(if marker { 0.08 } else { 0.05 }, 1.);
        }
        if !marker && self.input.shift {
            return prev * 0.6 + 0.92 * 0.4;
        }
        let Some(v) = self.speed else {
            return if marker { 0.48 } else { 0.42 };
        };
        if marker {
            prev * 0.72 + ((1. - (v / 2.4).min(0.85)) * gain).clamp(0.12, 1.) * 0.28
        } else {
            prev * 0.68 + ((1. - (v / 2.2).min(0.9)) * gain).clamp(0.08, 1.) * 0.32
        }
    }
}

fn stamp_distance(tool: Tool, x: f32, y: f32, w: f32, scale: f32) -> f32 {
    if tool == Tool::Pen {
        return (x * x + y * y).sqrt() - w * 0.5;
    }
    // Inverse rotation of the -22 degree, 2px radius chisel.
    let r = 2. * scale;
    let u = (0.92718387 * x - 0.3746066 * y).abs() - (5. * scale).max(w * 0.28) * 0.5 + r;
    let v = (0.3746066 * x + 0.92718387 * y).abs() - w * 0.5 + r;
    (u.max(0.).powi(2) + v.max(0.).powi(2)).sqrt() + u.max(v).min(0.) - r
}
// Composite in premultiplied 8-bit channels as in the demo's transparent canvas.
fn over(bg: u32, fg: u32, alpha: u32) -> u32 {
    if alpha == 0 {
        return bg;
    }
    let channel = |s: u32| {
        ((((fg >> s) & 255) * (alpha + 1) / 256) + (((bg >> s) & 255) * (256 - alpha) / 256)) << s
    };
    channel(16) | channel(8) | channel(0)
}
fn multiply(bg: u32, fg: u32) -> u32 {
    let channel = |s: u32| ((((bg >> s) & 255) * ((fg >> s) & 255) + 127) / 255) << s;
    channel(16) | channel(8) | channel(0)
}
impl Mark {
    pub(crate) fn brush_bounds(&self) -> Area {
        let bounds = self.bounds();
        let pad = (self.limits().1 * self.dpi as f32 / 96. * 0.6).ceil() as i32 + 1;
        Area {
            l: bounds.l - pad,
            t: bounds.t - pad,
            r: bounds.r + pad,
            b: bounds.b + pad,
        }
    }
    pub(crate) fn brush_pixels(&self, a: Area, mut pixel: impl FnMut(Point, f32)) -> f32 {
        self.append_pixels(a, &mut Progress::default(), |p, c, _| pixel(p, c))
    }
    fn append_pixels(
        &self,
        a: Area,
        state: &mut Progress,
        mut pixel: impl FnMut(Point, f32, bool),
    ) -> f32 {
        let m = self;
        let scale = m.dpi as f32 / 96.;
        let ink = m.tool == Tool::Pen;
        let Area { l, r, t, b } = a;
        m.stamps(state, |x, y, w, tip| {
            let d = w * 0.55 + 1.;
            for row in t.max((y - d).floor() as i32)..b.min((y + d).ceil() as i32) {
                for col in l.max((x - d).floor() as i32)..r.min((x + d).ceil() as i32) {
                    let dist = stamp_distance(
                        m.tool,
                        col as f32 + 0.5 - x,
                        row as f32 + 0.5 - y,
                        w,
                        scale,
                    );
                    // Integrate four subpixel scanlines at the round nib edge.
                    // The central pixel distance alone overfills thin curved strokes.
                    let coverage = if ink && dist.abs() < 0.71 {
                        let dx = (col as f32 + 0.5 - x).abs();
                        let dy = row as f32 + 0.5 - y;
                        let mut total = 0.;
                        for step in [-0.375, -0.125, 0.125, 0.375] {
                            let span = (w * w * 0.25 - (dy + step).powi(2)).max(0.).sqrt();
                            total +=
                                (span - dx + 0.5).clamp(0., 1.) - (-span - dx + 0.5).clamp(0., 1.);
                        }
                        total * 0.25
                    } else {
                        (0.5 - dist).clamp(0., 1.)
                    };
                    if coverage > 0. {
                        pixel(pt(col, row), coverage, tip);
                    }
                }
            }
        })
    }
}
pub fn draw(frame: &mut impl Canvas, clip: Area, m: &Mark) {
    draw_with_cut(frame, clip, m, None)
}
pub fn draw_with_cut(
    frame: &mut impl Canvas,
    clip: Area,
    m: &Mark,
    preview: Option<&crate::eraser::Cut>,
) {
    let (stride, height) = frame.dimensions();
    let bounds = m.brush_bounds();
    let l = bounds.l.max(clip.l).max(0);
    let t = bounds.t.max(clip.t).max(0);
    let r = bounds.r.min(clip.r).min(stride);
    let b = bounds.b.min(clip.b).min(height);
    if l >= r || t >= b {
        return;
    }
    // Union coverage before blending. Returning over the same text within one stroke
    // must not darken it; two distinct strokes can be undone independently.
    let pitch = (r - l) as usize;
    let ink = m.tool == Tool::Pen;
    let pixels = frame.pixels();
    let mut mask = if ink {
        Vec::new()
    } else {
        vec![0u8; pitch * (b - t) as usize]
    };
    // Omit erased pixels entirely. Only the antialiased boundary needs a copy
    // of the underlying layer since many pen stamps can cover the same pixel.
    let mut edges = std::collections::HashMap::new();
    let alpha = m.brush_pixels(Area { l, r, t, b }, |p, coverage| {
        let (col, row) = (p.x, p.y);
        let i = (row - t) as usize * pitch + (col - l) as usize;
        let index = (row * stride + col) as usize;
        if !m.cuts.is_empty() || preview.is_some() {
            let cut = m.cut_alpha(p).max(preview.map_or(0, |c| c.alpha(p)));
            if cut == 255 {
                return;
            }
            if cut != 0 {
                edges.entry(index).or_insert((pixels[index], cut));
            }
        }
        if ink {
            let pixel = &mut pixels[index];
            *pixel = over(*pixel, m.color, (coverage * 255.).round() as u32);
        } else {
            mask[i] += ((255 - mask[i]) as f32 * coverage).round() as u8;
        }
    });
    for (y, row) in mask.chunks_exact(pitch).enumerate() {
        let offset = (t as usize + y) * stride as usize + l as usize;
        for (p, &a) in pixels[offset..offset + pitch].iter_mut().zip(row) {
            if a == 0 {
                continue;
            }
            let opacity = (alpha * a as f32).round() as u32;
            let tint = over(0xffffff, m.color, opacity);
            *p = multiply(*p, tint);
        }
    }
    for (i, (base, coverage)) in edges {
        pixels[i] = crate::raster::blend(pixels[i], base, coverage as u32);
    }
}

/// One append-only stroke on a stable background. Drop when the stroke ends.
/// Only the provisional tip is undone as the pen changes direction.
/// Marker opacity depends on the last pressure, so retain coverage and original
/// RGB for the touched pixels and re-tint them without replaying geometry.
#[derive(Default)]
pub struct Preview {
    progress: Progress,
    tip: Vec<(usize, u32)>,
    marker: std::collections::HashMap<usize, (u32, u8)>,
    marker_bounds: Option<Area>,
}

impl Preview {
    pub fn append(&mut self, frame: &mut impl Canvas, clip: Area, m: &Mark) -> Option<Area> {
        let (stride, height) = frame.dimensions();
        if self.progress.count >= m.path.len() {
            return None;
        }
        let clip = Area {
            l: clip.l.max(0),
            t: clip.t.max(0),
            r: clip.r.min(stride),
            b: clip.b.min(height),
        };
        let pixels = frame.pixels();
        let mut bounds = None;
        let old_alpha = self.progress.alpha;
        let tint = |base, a: u8, alpha: f32| {
            multiply(
                base,
                over(0xffffff, m.color, (alpha * a as f32).round() as u32),
            )
        };
        let include = |bounds: &mut Option<Area>, p: Point| {
            let a = bounds.get_or_insert(Area {
                l: p.x,
                r: p.x + 1,
                t: p.y,
                b: p.y + 1,
            });
            a.l = a.l.min(p.x);
            a.r = a.r.max(p.x + 1);
            a.t = a.t.min(p.y);
            a.b = a.b.max(p.y + 1);
        };
        for (i, color) in self.tip.drain(..).rev() {
            pixels[i] = color;
            include(&mut bounds, pt(i as i32 % stride, i as i32 / stride));
        }
        let alpha = m.append_pixels(clip, &mut self.progress, |p, coverage, tip| {
            include(&mut bounds, p);
            let i = (p.y * stride + p.x) as usize;
            if m.tool == Tool::Pen {
                if tip {
                    self.tip.push((i, pixels[i]));
                }
                pixels[i] = over(pixels[i], m.color, (coverage * 255.).round() as u32);
            } else {
                let (base, a) = self.marker.entry(i).or_insert((pixels[i], 0));
                let increase = ((255 - *a) as f32 * coverage).round() as u8;
                if increase != 0 {
                    *a += increase;
                    pixels[i] = tint(*base, *a, old_alpha);
                }
            }
        });
        if m.tool == Tool::Highlighter {
            let damage = bounds;
            if let Some(old) = self.marker_bounds {
                include(&mut bounds, pt(old.l, old.t));
                include(&mut bounds, pt(old.r - 1, old.b - 1));
            }
            self.marker_bounds = bounds;
            if alpha == old_alpha {
                return damage;
            }
            for (&i, &(base, a)) in &self.marker {
                pixels[i] = tint(base, a, alpha);
            }
        }
        bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Frame([u32; 64 * 64]);
    impl Canvas for Frame {
        fn dimensions(&self) -> (i32, i32) {
            (64, 64)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    #[test]
    fn live_brush_matches_full_render_after_every_batch() {
        let clip = Area {
            l: 2,
            t: 3,
            r: 58,
            b: 59,
        };
        for (tool, hardware) in [
            (Tool::Pen, false),
            (Tool::Pen, true),
            (Tool::Highlighter, false),
            (Tool::Highlighter, true),
        ] {
            for batch in [1, 4, 13] {
                let mut preview = Preview::default();
                let mut live = Frame([0xc8d3da; 4096]);
                let mut m = Mark::new(tool, pt(13, 18), 0x4599cd, 6);
                m.start_brush(
                    Input {
                        pressure: hardware.then_some(0.2),
                        ..Default::default()
                    },
                    10,
                );
                for step in 0..20 {
                    for i in step * batch..(step + 1) * batch {
                        m.brush_to(
                            pt(i * 19 % 64, i * 43 % 64),
                            Input {
                                time_ms: i as u32 * 4,
                                pressure: hardware.then_some((i % 9 + 1) as f32 / 10.),
                                shift: i % 7 == 0,
                            },
                        );
                    }
                    let old = live.0;
                    let dirty = preview.append(&mut live, clip, &m);
                    let mut full = Frame([0xc8d3da; 4096]);
                    draw(&mut full, clip, &m);
                    assert!(full.0 == live.0, "{tool:?} batch={batch} step={step}");
                    for (i, p) in old.iter().enumerate() {
                        if *p != live.0[i] {
                            assert!(dirty.unwrap().contains(pt(i as i32 % 64, i as i32 / 64)));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn highlight_blends_once_per_stroke() {
        let mut m = Mark::new(Tool::Highlighter, pt(10, 32), 0xfacc15, 4);
        let input = Input {
            pressure: Some(0.5),
            shift: true,
            ..Default::default()
        };
        m.start_brush(input, 10);
        m.brush_to(pt(52, 41), input);
        assert_eq!(m.end, pt(52, 32));
        m.brush_to(pt(10, 28), input);
        let mut f = Frame([0xffffff; 4096]);
        let center = 32 * 64 + 30;
        f.0[center + 1] = 0;
        let sel = Area::between(pt(15, 0), pt(44, 64));
        draw(&mut f, sel, &m);
        assert_eq!(f.0[center], 0xfdeba4);
        assert_eq!(f.0[center + 1], 0);
        assert_eq!(f.0[center + 15], 0xffffff);
        assert!(m.brush_hit(pt(30, 37)));
        let first = f.0[center];
        draw(&mut f, sel, &m);
        assert!(f.0[center] < first);
    }
    #[test]
    fn pressure_tracks_velocity_and_pen_override() {
        for marker in [false, true] {
            let slow = Sample {
                speed: Some(0.02),
                ..Default::default()
            };
            let fast = Sample {
                speed: Some(4.),
                ..Default::default()
            };
            assert!(slow.pressure(marker, 10, 0.5) > fast.pressure(marker, 10, 0.5));
            let pen = Sample {
                input: Input {
                    pressure: Some(0.5),
                    shift: true,
                    time_ms: 1,
                },
                ..fast
            };
            assert_eq!(pen.pressure(marker, 16, 0.1), 0.8);
            assert_eq!(pen.pressure(marker, 4, 0.9), 0.2);
        }
    }
}

#[test]
fn thin_ink_has_no_gaps_on_sparse_input() {
    let mut m = Mark::new(Tool::Pen, pt(2, 4), 0, 2);
    let input = Input {
        time_ms: 0,
        pressure: Some(0.05),
        shift: false,
    };
    m.start_brush(input, 10);
    m.brush_to(pt(402, 4), input);
    let mut last = 2.;
    m.stamps(&mut Progress::default(), |x, _, w, _| {
        assert!(x - last <= w + 0.01);
        last = x;
    });
    assert_eq!(last, 402.);
}
