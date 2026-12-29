//! Coverage masks in physical pixels. Blend only the covered part of the DIB.
use crate::model::*;

/// Top-down, tightly packed RGB pixels in a u32 per pixel.
pub trait Canvas {
    fn dimensions(&self) -> (i32, i32);
    fn pixels(&mut self) -> &mut [u32];
}

pub fn blend(bg: u32, fg: u32, alpha: u32) -> u32 {
    let alpha = alpha.min(255);
    let channel = |shift: u32| {
        ((((bg >> shift) & 255) * (255 - alpha) + ((fg >> shift) & 255) * alpha + 127) / 255)
            << shift
    };
    channel(16) | channel(8) | channel(0)
}

use zeno::{Command, Mask, PathBuilder, Stroke, Vector};

fn xy(p: Point) -> Vector {
    Vector::new(p.x as f32, p.y as f32)
}

fn paint(frame: &mut impl Canvas, clip: Area, path: &[Command], color: u32, width: f32) {
    let mut mask = Mask::new(path);
    let mut stroke = Stroke::new(width);
    if width > 0. {
        mask.style(stroke.cap(zeno::Cap::Round).join(zeno::Join::Round));
    }
    let (coverage, pos) = mask.render();
    let pitch = pos.width as i32;
    let (stride, height) = frame.dimensions();
    // Direct DIB access does not inherit the GDI selection clip.
    let left = pos.left.max(clip.l).max(0);
    let right = (pos.left + pitch).min(clip.r).min(stride);
    let top = pos.top.max(clip.t).max(0);
    let bottom = (pos.top + pos.height as i32).min(clip.b).min(height);
    if left >= right || top >= bottom {
        return;
    }
    let pixels = frame.pixels();
    for y in top..bottom {
        let offset = ((y - pos.top) * pitch + left - pos.left) as usize;
        let dst = &mut pixels[(y * stride + left) as usize..(y * stride + right) as usize];
        for (p, &alpha) in dst.iter_mut().zip(&coverage[offset..]) {
            match alpha {
                0 => (),
                255 => *p = color,
                _ => *p = blend(*p, color, alpha as u32),
            }
        }
    }
}

/// Both layers sit inside the hit rectangle, even on a monitor edge.
pub fn rounded(frame: &mut impl Canvas, a: Area, r: i32, border: u32, width: i32, fill: u32) {
    for (inset, color) in [(0, border), (width, fill)] {
        let w = a.w() - 2 * inset;
        let h = a.h() - 2 * inset;
        if w <= 0 || h <= 0 {
            continue;
        }
        let mut path = Vec::new();
        let radius = (r - inset).max(0) as f32;
        path.add_round_rect(
            ((a.l + inset) as f32, (a.t + inset) as f32),
            w as f32,
            h as f32,
            radius,
            radius,
        );
        paint(frame, a, &path, color, 0.);
    }
}

pub fn disc(frame: &mut impl Canvas, clip: Area, p: Point, r: f32, color: u32, width: f32) {
    let mut path = Vec::new();
    path.add_circle(xy(p), r);
    paint(frame, clip, &path, color, width);
}

pub fn arrow(frame: &mut impl Canvas, clip: Area, m: &Mark, width: f32) {
    let p = xy(m.arrow_start());
    let q = xy(m.end);
    let delta = q - p;
    let len = delta.length();
    if len < 1. {
        return;
    }
    let double = m.arrow == Arrow::Double;
    let open = m.arrow == Arrow::OpenCurve;
    let bend = m.arrow.bend();
    let control = (p + q) * 0.5 + Vector::new(-delta.y, delta.x) * (bend * 0.5);
    let scale = m.dpi as f32 / 96.;
    let step = m.tool == Tool::Number;
    let width = if step {
        (m.width as f32 + 0.5) * scale
    } else {
        width
    };
    let nominal = if step {
        (8. + 2. * m.width as f32) * scale
    } else {
        (8. + 2.2 * m.width as f32).clamp(10., 56.) * scale
    };
    let head = nominal.min(len * if double { 0.45 } else { 0.8 });
    let span = if step {
        nominal.min(44. * scale)
    } else {
        (6. + 1.8 * m.width as f32).clamp(8., 44.) * scale
    };
    let half_span = span * 0.5 * head / nominal;
    // Fit the shaft inside short arrowheads, keeping hollow tips open.
    let width = width.min(half_span * 1.2).max(1.);
    let mut tip = |at: Vector, from: Vector| {
        let axis = (from - at).normalize() * head;
        let base = at + axis;
        let wing = Vector::new(-axis.y, axis.x) * (half_span / head);
        let mut path = Vec::new();
        path.move_to(base + wing).line_to(at).line_to(base - wing);
        if !open {
            path.close();
        }
        paint(
            frame,
            clip,
            &path,
            m.color,
            if m.arrow == Arrow::Hollow {
                width.min(half_span * 0.55).max(1.)
            } else if open {
                width
            } else {
                0.
            },
        );
        base
    };
    let end = tip(q, control);
    let start = if double { tip(p, q) } else { p };
    let mut shaft = Vec::new();
    shaft.move_to(start);
    if bend == 0. {
        shaft.line_to(end);
    } else {
        let t = if open { 1. } else { 1. - head / len };
        shaft.quad_to(p + (control - p) * t, if open { q } else { end });
    }
    paint(frame, clip, &shaft, m.color, width);
}

pub fn outline(frame: &mut impl Canvas, clip: Area, m: &Mark, width: f32) {
    let mut path = Vec::new();
    let p = xy(m.start);
    let q = xy(m.end);
    let a = Area::between(m.start, m.end);
    match m.tool {
        Tool::Pen | Tool::Highlighter => return crate::brush::draw(frame, clip, m),
        Tool::Rect | Tool::Oval if a.w() == 0 || a.h() == 0 => return,
        Tool::Oval => {
            path.add_ellipse((p + q) * 0.5, a.w() as f32 / 2., a.h() as f32 / 2.);
        }
        Tool::Rect => {
            let r = m.dpi as f32 / 8.;
            path.add_round_rect((a.l as f32, a.t as f32), a.w() as f32, a.h() as f32, r, r);
        }
        _ => unreachable!(),
    }
    paint(frame, clip, &path, m.color, width);
}

// Extract outlines from the same bundled faces as the desktop and native editor.
// Vector coverage keeps step numbers and controls smooth on every capture surface.
#[derive(Default)]
struct Outline(Vec<Command>);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to((x1, y1), (x, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.curve_to((x1, y1), (x2, y2), (x, y));
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn caption_face(bold: bool) -> &'static ttf_parser::Face<'static> {
    use possu_core::brand::{HARMONY_BOLD, HARMONY_MEDIUM};
    use std::sync::LazyLock;
    static FACES: LazyLock<[ttf_parser::Face<'static>; 2]> = LazyLock::new(|| {
        [HARMONY_MEDIUM, HARMONY_BOLD]
            .map(|data| ttf_parser::Face::parse(data, 0).expect("bundled HarmonyOS Sans SC"))
    });
    &FACES[usize::from(bold)]
}

pub fn caption(
    frame: &mut impl Canvas,
    clip: Area,
    center: Point,
    text: &str,
    size: i32,
    bold: bool,
    color: u32,
) {
    let face = caption_face(bold);
    let scale = size as f32 / face.units_per_em() as f32;
    let glyphs = text.chars().filter_map(|c| face.glyph_index(c)).map(|id| {
        (
            id,
            face.glyph_hor_advance(id).unwrap_or_default() as f32 * scale,
        )
    });
    let mut x = center.x as f32 - glyphs.clone().map(|(_, advance)| advance).sum::<f32>() * 0.5;
    let baseline = center.y as f32
        + if text.is_ascii() {
            (size as f32 * 0.365).round()
        } else {
            size as f32 * 0.38
        };
    let mut path = Outline::default();
    for (id, advance) in glyphs {
        let start = path.0.len();
        face.outline_glyph(id, &mut path);
        let transform = zeno::Transform::scale(scale, -scale).then_translate(x, baseline);
        for command in &mut path.0[start..] {
            *command = command.transform(&transform);
        }
        x += advance;
    }
    if !path.0.is_empty() {
        paint(frame, clip, &path.0, color, 0.);
    }
}

pub fn stepper(frame: &mut impl Canvas, a: Area, dpi: i32, compact: bool) {
    let scale = dpi as f32 / 96.;
    let (w, h, color) = if compact {
        (2.75, 4.5, 0x475569)
    } else {
        (3.25, 5.5, 0x334155)
    };
    let center = Vector::new((a.l + a.r) as f32 * 0.5, (a.t + a.b) as f32 * 0.5);
    let x = Vector::new(w * scale, 0.);
    let y = Vector::new(0., h * scale);
    let mut path = Vec::new();
    path.move_to(center - y)
        .line_to(center + x)
        .line_to(center + y)
        .line_to(center - x)
        .close();
    paint(frame, a, &path, color, 0.);
}

pub fn text_border(frame: &mut impl Canvas, clip: Area, a: Area, dpi: i32, color: u32) {
    let scale = dpi as f32 / 96.;
    let mut path = Vec::new();
    let inset = scale / 2.;
    path.add_round_rect(
        (a.l as f32 + inset, a.t as f32 + inset),
        a.w() as f32 - scale,
        a.h() as f32 - scale,
        3.5 * scale,
        3.5 * scale,
    );
    paint(frame, clip, &path, color, scale);
}

/// Temporary measuring guides are drawn after annotations, never into history.
pub fn ruler(frame: &mut impl Canvas, clip: Area, m: crate::measure::Measurement, dpi: i32) {
    let scale = dpi as f32 / 96.;
    let color = possu_core::brand::CAPTURE_FOCUS;
    let (a, b) = (xy(m.start), xy(m.end));
    let mut path = Vec::new();
    if a.x != b.x && a.y != b.y {
        let corner = Vector::new(b.x, a.y);
        for (from, to) in [(a, corner), (corner, b)] {
            let length = (to - from).length();
            let unit = (to - from) * (1. / length);
            let mut offset = 0.;
            while offset < length {
                path.move_to(from + unit * offset)
                    .line_to(from + unit * (offset + 4. * scale).min(length));
                offset += 7. * scale;
            }
        }
        paint(frame, clip, &path, 0x94a3b8, scale);
        path.clear();
    }
    if m.start != m.end {
        path.move_to(a).line_to(b);
        paint(frame, clip, &path, color, 1.5 * scale);
    }
    for p in [m.start, m.end] {
        disc(frame, clip, p, 3.5 * scale, color, 0.);
        disc(frame, clip, p, 2.5 * scale, 0xffffff, 0.);
    }
}

pub fn translucent_panel(frame: &mut impl Canvas, a: Area, r: i32, color: u32, opacity: u8) {
    let mut path = Vec::new();
    path.add_round_rect((0., 0.), a.w() as f32, a.h() as f32, r as f32, r as f32);
    let (mask, _) = Mask::new(&path[..])
        .size(a.w() as u32, a.h() as u32)
        .render();
    let (w, h) = frame.dimensions();
    let pixels = frame.pixels();
    for y in a.t.max(0)..a.b.min(h) {
        for x in a.l.max(0)..a.r.min(w) {
            let dst = &mut pixels[(y * w + x) as usize];
            let alpha = mask[((y - a.t) * a.w() + x - a.l) as usize] as u32;
            *dst = blend(*dst, color, (alpha * opacity as u32 + 127) / 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmony_covers_editor_captions() {
        for bold in [false, true] {
            for ch in "0123456789px普通带箭头删除(Del)".chars() {
                let face = caption_face(bold);
                let id = face.glyph_index(ch).unwrap();
                assert!(
                    face.outline_glyph(id, &mut Outline::default()).is_some(),
                    "{ch}"
                );
            }
        }
    }

    struct Buffer([u32; 32 * 32]);
    impl Canvas for Buffer {
        fn dimensions(&self) -> (i32, i32) {
            (32, 32)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }

    #[test]
    fn coverage_is_antialiased_and_clipped() {
        let mut frame = Buffer([0; 32 * 32]);
        disc(
            &mut frame,
            Area {
                l: 16,
                t: 0,
                r: 32,
                b: 32,
            },
            pt(16, 16),
            9.5,
            0xffffff,
            0.,
        );
        assert_eq!(frame.0[16 * 32 + 16], 0xffffff);
        assert!(
            frame
                .0
                .as_chunks::<32>()
                .0
                .iter()
                .all(|row| row[..16].iter().all(|&p| p == 0))
        );
        assert!(frame.0.iter().any(|&p| p > 0 && p < 0xffffff));
    }

    #[test]
    fn coverage_endpoints_preserve_rgb() {
        assert_eq!(blend(0x112233, 0x998877, 0), 0x112233);
        assert_eq!(blend(0x112233, 0x998877, 255), 0x998877);
        assert_eq!(blend(0, 0xffffff, 128), 0x808080);
    }
}
