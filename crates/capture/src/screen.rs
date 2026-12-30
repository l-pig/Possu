use crate::{
    model::{Area, Point},
    properties::area,
    raster::Canvas,
};
use deskwing::capture::{self, Monitor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    pub rect: Area,
    pub dpi: i32,
}

pub struct Desktop {
    template: Monitor,
    bounds: Area,
    monitors: Vec<Display>,
}

pub struct Region(Monitor);

fn bounds(monitors: &[Display]) -> Option<Area> {
    let mut out = monitors.first()?.rect;
    for &Display { rect: m, .. } in monitors {
        if m.l >= m.r || m.t >= m.b {
            return None;
        }
        out.l = out.l.min(m.l);
        out.t = out.t.min(m.t);
        out.r = out.r.max(m.r);
        out.b = out.b.max(m.b);
    }
    out.r.checked_sub(out.l)?;
    out.b.checked_sub(out.t)?;
    Some(out)
}

impl Desktop {
    pub fn open() -> Option<Self> {
        let displays = capture::monitors().ok()?;
        let template = displays.first()?.clone();
        let monitors = displays
            .iter()
            .map(|m| {
                Some(Display {
                    dpi: (m.scale_factor * 96.0).round().clamp(96., 768.) as i32,
                    rect: Area {
                        l: m.x,
                        t: m.y,
                        r: m.x.checked_add(m.width.try_into().ok()?)?,
                        b: m.y.checked_add(m.height.try_into().ok()?)?,
                    },
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            template,
            bounds: bounds(&monitors)?,
            monitors,
        })
    }
    pub fn bounds(&self) -> Area {
        self.bounds
    }

    /// Local coordinates relative to the top left of the frozen desktop.
    pub fn displays(&self) -> &[Display] {
        &self.monitors
    }
    pub fn local_monitors(&self) -> Vec<Display> {
        self.monitors
            .iter()
            .map(|&Display { rect: m, dpi }| Display {
                dpi,
                rect: area(m.l - self.bounds.l, m.t - self.bounds.t, m.w(), m.h()),
            })
            .collect()
    }

    pub fn region(&self, rect: Area) -> Option<Region> {
        if rect.l < self.bounds.l
            || rect.t < self.bounds.t
            || rect.r > self.bounds.r
            || rect.b > self.bounds.b
            || rect.l >= rect.r
            || rect.t >= rect.b
            || i64::from(rect.w()) * i64::from(rect.h()) > 100_000_000
        {
            return None;
        }
        let mut m = self.template.clone();
        m.x = rect.l;
        m.y = rect.t;
        m.width = rect.w() as u32;
        m.height = rect.h() as u32;
        Some(Region(m))
    }
}
/// Largest intersection for spanning pins. Fall back to the nearest display
/// for points in a gap or windows outside the current display configuration.
pub fn display_for(monitors: &[Display], rect: Area) -> Option<Display> {
    monitors.iter().copied().min_by_key(|d| {
        let overlap = |l: i32, r: i32| i64::from(r) - i64::from(l);
        let x = overlap(rect.l.max(d.rect.l), rect.r.min(d.rect.r));
        let y = overlap(rect.t.max(d.rect.t), rect.b.min(d.rect.b));
        let pixels = x.max(0).saturating_mul(y.max(0));
        let dx = x.min(0);
        let dy = y.min(0);
        (
            -pixels,
            dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)),
        )
    })
}
pub fn nearest(monitors: &[Display], p: Point) -> Option<Display> {
    display_for(
        monitors,
        Area {
            l: p.x,
            t: p.y,
            r: p.x.saturating_add(1),
            b: p.y.saturating_add(1),
        },
    )
}
impl Region {
    pub fn read(&self, dst: &mut impl Canvas) -> bool {
        let Ok(frame) = self.0.capture() else {
            return false;
        };
        if frame.width() != self.0.width || frame.height() != self.0.height {
            return false;
        }
        copy_rgb(
            frame.data(),
            frame.width() as usize,
            frame.height() as usize,
            dst,
        )
    }
}
fn copy_rgb(bytes: &[u8], w: usize, h: usize, dst: &mut impl Canvas) -> bool {
    let (dw, dh) = dst.dimensions();
    if dw <= 0
        || dh <= 0
        || w == 0
        || h == 0
        || w > dw as usize
        || h > dh as usize
        || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(bytes.len())
    {
        return false;
    }
    let pixels = dst.pixels();
    if (dw as usize).checked_mul(dh as usize) != Some(pixels.len()) {
        return false;
    }
    for (row, rgba) in pixels
        .chunks_exact_mut(dw as usize)
        .zip(bytes.chunks_exact(w * 4))
    {
        for (p, &[r, g, b, _]) in row[..w].iter_mut().zip(rgba.as_chunks::<4>().0) {
            *p = u32::from_be_bytes([0, r, g, b]);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::pt;
    struct Buffer([u32; 8]);
    impl Canvas for Buffer {
        fn dimensions(&self) -> (i32, i32) {
            (4, 2)
        }
        fn pixels(&mut self) -> &mut [u32] {
            &mut self.0
        }
    }
    #[test]
    fn negative_origins_and_gaps() {
        let screens = [
            Display {
                rect: area(-1280, -200, 1280, 720),
                dpi: 144,
            },
            Display {
                rect: area(0, 0, 1920, 1080),
                dpi: 96,
            },
        ];
        assert_eq!(
            display_for(&screens, area(-220, 50, 300, 180)).unwrap().dpi,
            144
        );
        assert_eq!(
            display_for(&screens, area(-20, 50, 300, 180)).unwrap().dpi,
            96
        );
        assert_eq!(bounds(&screens), Some(area(-1280, -200, 3200, 1280)));
        assert_eq!(nearest(&screens, pt(-1, 1)), Some(screens[0]));
        assert_eq!(nearest(&screens, pt(0, 1)), Some(screens[1]));
        assert_eq!(nearest(&screens, pt(-15, 900)), Some(screens[1]));
        assert_eq!(bounds(&[]), None);
    }
    #[test]
    fn top_down_rgb_preserves_padding() {
        let mut b = Buffer([7; 8]);
        assert!(copy_rgb(&[255, 1, 2, 255, 3, 4, 255, 0], 1, 2, &mut b));
        assert_eq!(b.0, [0xff0102, 7, 7, 7, 0x0304ff, 7, 7, 7]);
        assert!(!copy_rgb(&[1; 8], 2, 2, &mut b));
    }
    #[test]
    #[ignore = "requires a dedicated test display"]
    fn live_region() {
        let d = Desktop::open().unwrap();
        let m = d.monitors[0].rect;
        let r = d.region(area(m.l + 3, m.t + 2, 3, 2)).unwrap();
        let mut b = Buffer([u32::MAX; 8]);
        for _ in 0..2 {
            assert!(r.read(&mut b));
            assert!(b.0[0] <= 0xffffff);
            assert_eq!(b.0[3], u32::MAX);
        }
        assert!(d.region(area(d.bounds.l - 1, 0, 1, 1)).is_none());
    }
}
