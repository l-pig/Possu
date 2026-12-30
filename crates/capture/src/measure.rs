//! Endpoints are physical desktop pixels, independent of the overlay DPI.
use crate::model::{Area, Point, distance, pt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub start: Point,
    pub end: Point,
}

use crate::properties::area;
#[derive(Default)]
pub struct Ruler {
    pub measurement: Option<Measurement>,
    pub dragging: bool,
    pub copied: bool,
}

impl Measurement {
    pub fn readout_box(
        self,
        screen: Area,
        bar: Area,
        chosen: bool,
        d: impl Fn(i32) -> i32,
    ) -> Area {
        let m = self;
        let p = m.end;

        let (w, h) = (d(212).min(screen.w()), d(28).min(screen.h()));
        let x = if p.x + d(16) + w <= screen.r {
            p.x + d(16)
        } else {
            p.x - d(16) - w
        };
        let x = x.clamp(screen.l, screen.r - w);
        let top = p.y - d(16) - h;
        let bottom = p.y + d(16);

        let above = if m.start.y < p.y {
            [bottom, top]
        } else {
            [top, bottom]
        };
        for y in above {
            if y >= screen.t
                && y + h <= screen.b
                && (!chosen || y + h <= bar.t || y >= bar.b || x + w <= bar.l || x >= bar.r)
            {
                return area(x, y, w, h);
            }
        }
        area(x, top.clamp(screen.t, screen.b - h), w, h)
    }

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
    fn readout_avoids_toolbar_and_stays_in_monitor() {
        let m = Measurement::new(pt(450, 120));
        let rect = m.readout_box(SCREEN, area(200, 76, 300, 28), true, |n| n);
        assert_eq!(rect, area(222, 136, 212, 28));
        let small = area(-64, 0, 64, 20);
        assert_eq!(
            Measurement::new(pt(-1, 0)).readout_box(small, small, false, |n| n),
            small
        );
    }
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
