//! Endpoints are physical desktop pixels, independent of the overlay DPI.
use crate::model::{Area, Point, distance, pt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub start: Point,
    pub end: Point,
}

impl Measurement {
    pub fn new(start: Point) -> Self {
        Self { start, end: start }
    }

    pub fn adjust(&mut self, target: Point, bounds: Area, snap: bool) {
        let a = self.start;
        let b = pt(
            target.x.clamp(bounds.l, bounds.r - 1),
            target.y.clamp(bounds.t, bounds.b - 1),
        );
        self.end = if snap {
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let (w, h) = (dx.abs(), dy.abs());
            // Choose the closest of the eight rays, then project onto it.
            let threshold = std::f64::consts::FRAC_PI_8.tan();
            if h as f64 <= w as f64 * threshold {
                pt(b.x, a.y)
            } else if w as f64 <= h as f64 * threshold {
                pt(a.x, b.y)
            } else {
                let max_x = if dx < 0 {
                    a.x - bounds.l
                } else {
                    bounds.r - 1 - a.x
                };
                let max_y = if dy < 0 {
                    a.y - bounds.t
                } else {
                    bounds.b - 1 - a.y
                };
                let span = ((w + h + 1) / 2).min(max_x).min(max_y);
                pt(a.x + dx.signum() * span, a.y + dy.signum() * span)
            }
        } else {
            b
        };
    }

    pub fn dimensions(self) -> (u32, u32, f32) {
        (
            self.start.x.abs_diff(self.end.x),
            self.start.y.abs_diff(self.end.y),
            distance(self.start, self.end),
        )
    }

    pub fn readout(self) -> String {
        let (w, h, len) = self.dimensions();
        format!("{w} × {h} px (L: {len:.1} px)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Area = Area {
        l: 0,
        t: 0,
        r: 500,
        b: 300,
    };

    #[test]
    fn physical_readout() {
        let mut m = Measurement::new(pt(260, 100));
        m.adjust(pt(20, 56), SCREEN, false);
        assert_eq!(m.readout(), "240 × 44 px (L: 244.0 px)");
        m.adjust(pt(263, 96), SCREEN, false);
        assert_eq!(m.dimensions(), (3, 4, 5.));
        m.adjust(m.start, SCREEN, true);
        assert_eq!(m.dimensions(), (0, 0, 0.));
    }

    #[test]
    fn snap_and_clip() {
        let mut m = Measurement::new(pt(120, 100));
        for (target, end) in [
            (pt(32, 70), pt(32, 100)),
            (pt(133, 249), pt(120, 249)),
            (pt(180, 60), pt(170, 50)),
            (pt(10, 250), pt(0, 220)),
        ] {
            m.adjust(target, SCREEN, true);
            assert_eq!(m.end, end);
        }
        m.adjust(pt(501, -2), SCREEN, false);
        assert_eq!(m.end, pt(499, 0));
    }
}
