//! An erasure belongs to the brush layers present at the time of the gesture.
//! Later strokes, the source image and every other annotation remain untouched.
use crate::model::*;
use std::sync::Arc;
use zeno::{Cap, Join, Mask, PathBuilder, Stroke};

#[derive(Clone)]
pub struct Cut {
    bounds: Area,
    width: usize,
    pixels: Arc<[u8]>,
}
impl Cut {
    pub fn new(m: &Mark, clip: Area) -> Self {
        debug_assert_eq!(m.tool, Tool::Eraser);
        let diameter = m.width as f32 * m.dpi as f32 / 96.;
        let mut path = Vec::new();
        let xy = |p: Point| (p.x as f32, p.y as f32);
        let dot = m.path.len() == 1;
        if dot {
            path.add_circle(xy(m.start), diameter / 2.);
        } else {
            path.move_to(xy(m.start));
            for &p in &m.path[1..] {
                path.line_to(xy(p));
            }
        }
        let mut stroke = Stroke::new(diameter);
        let mut mask = Mask::new(&path[..]);
        if !dot {
            mask.style(stroke.cap(Cap::Round).join(Join::Round));
        }
        let (mut pixels, pos) = mask.render();
        let width = pos.width as usize;
        let bounds = Area {
            l: pos.left,
            t: pos.top,
            r: pos.left + pos.width as i32,
            b: pos.top + pos.height as i32,
        };
        if bounds.l < clip.l || bounds.r > clip.r || bounds.t < clip.t || bounds.b > clip.b {
            for (i, alpha) in pixels.iter_mut().enumerate() {
                if !clip.contains(pt(
                    bounds.l + (i % width) as i32,
                    bounds.t + (i / width) as i32,
                )) {
                    *alpha = 0;
                }
            }
        }
        Self {
            bounds,
            width,
            pixels: pixels.into(),
        }
    }

    pub(crate) fn transform(&mut self, scale: impl Fn(Point) -> Point) {
        let a = self.bounds;
        self.bounds = Area::between(scale(pt(a.l, a.t)), scale(pt(a.r, a.b)));
    }

    pub(crate) fn alpha(&self, p: Point) -> u8 {
        let a = self.bounds;
        if !a.contains(p) {
            return 0;
        }
        let x = (p.x - a.l) as usize * self.width / a.w() as usize;
        let y = (p.y - a.t) as usize * (self.pixels.len() / self.width) / a.h() as usize;
        self.pixels[y * self.width + x]
    }

    // Determine whether to replace or remove the mark. Empty gestures leave redo intact.
    pub(crate) fn effect(&self, m: &Mark) -> (bool, bool) {
        if !m.tool.brush() {
            return (false, true);
        }
        let a = m.brush_bounds();
        let b = self.bounds;
        if a.l >= b.r || a.r <= b.l || a.t >= b.b || a.b <= b.t {
            return (false, true);
        }
        let (mut touched, mut remains) = (false, false);
        m.brush_pixels(a, |p, coverage| {
            if (touched && remains) || coverage <= 0. {
                return;
            }
            let before = m.cut_alpha(p);
            let after = self.alpha(p);
            touched |= after > before;
            remains |= before.max(after) < 255;
        });
        (touched, remains)
    }
}
impl Mark {
    pub(crate) fn cut_alpha(&self, p: Point) -> u8 {
        self.cuts.iter().map(|a| a.alpha(p)).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{brush, raster::Canvas};
    const BACK: u32 = 0x456789;
    struct Frame([u32; 96 * 96]);
    impl Canvas for Frame {
        fn dimensions(&self) -> (i32, i32) {
            (96, 96)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    fn clip() -> Area {
        Area::between(pt(0, 0), pt(96, 96))
    }
    fn render(history: &History, preview: Option<&Cut>) -> Vec<u32> {
        let mut out = Frame([BACK; 96 * 96]);
        for m in &history.marks {
            if m.tool.brush() {
                brush::draw_with_cut(&mut out, clip(), m, preview);
            }
        }
        out.0.to_vec()
    }
    fn line(t: Tool, y: i32) -> Mark {
        let mut m = Mark::new(t, pt(10, y), t.defaults().color, 4);
        m.extend(pt(84, y));
        m
    }
    fn swipe() -> Cut {
        let mut m = Mark::new(Tool::Eraser, pt(48, 8), 0, 16);
        m.extend(pt(48, 88));
        Cut::new(&m, clip())
    }
    #[test]
    fn partial_erase_preserves_background_and_history() {
        let mut history = History::default();
        history.commit(line(Tool::Highlighter, 32));
        history.commit(Mark::new(Tool::Pen, pt(48, 49), 0, 4));
        history.commit(line(Tool::Pen, 65));
        let original = render(&history, None);
        let cut = swipe();
        let preview = render(&history, Some(&cut));
        history.erase(cut);
        assert_eq!(history.marks.len(), 2);
        assert_eq!(preview, render(&history, None));
        for y in [32, 65] {
            assert_eq!(preview[y * 96 + 48], BACK);
            assert_ne!(preview[y * 96 + 20], BACK);
            assert!(!history.marks[usize::from(y == 65)].hit(pt(48, y as i32)));
        }
        history.undo();
        assert_eq!(render(&history, None), original);
        history.redo();
        assert_eq!(render(&history, None), preview);
        history.commit(line(Tool::Pen, 65));
        assert_ne!(render(&history, None)[65 * 96 + 48], BACK);
    }
    #[test]
    fn dot_erase_moves_with_mark_and_empty_erase_keeps_redo() {
        let mut history = History::default();
        history.commit(line(Tool::Pen, 32));
        let spot = Mark::new(Tool::Eraser, pt(48, 32), 0, 12);
        history.erase(Cut::new(&spot, clip()));
        let m = &history.marks[0];
        assert!(!m.hit(pt(48, 32)));
        let moved = m.transformed(m.bounds().moved(pt(8, 20), clip()));
        assert!(!moved.hit(pt(56, 52)));
        assert!(moved.hit(pt(22, 52)));
        history.undo();
        history.erase(Cut::new(
            &Mark::new(Tool::Eraser, pt(48, 75), 0, 12),
            clip(),
        ));
        assert!(history.can_redo());
    }
    #[test]
    fn eraser_protects_non_brush_layers() {
        let mut h = History::default();
        for tool in [
            Tool::Rect,
            Tool::Oval,
            Tool::Text,
            Tool::Arrow,
            Tool::Number,
            Tool::Mosaic,
        ] {
            let mut m = Mark::new(tool, pt(40, 30), 0, 2);
            m.text = "文字".into();
            m.extend(pt(55, 60));
            h.commit(m);
        }
        h.erase(swipe());
        assert_eq!(h.marks.len(), 6);
        h.undo();
        assert_eq!(h.marks.len(), 5);
    }
}
