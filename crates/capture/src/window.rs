//! Physical window layout and modal input shared by screen tool backends.
mod snap;
use crate::{
    model::{Area, Point},
    properties::area,
};
pub use snap::SnapWindow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Close,
    DisplayChanged,
    Paint,
    Timer(usize),
    Key { key: Key, repeat: bool, ctrl: bool },
    Press(Point),
    Move(Point),
    Release,
    Cancel,
    Wheel { screen: Point, delta: i16 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Tab,
    Enter,
    Space,
    F3,
    C,
    T,
    S,
    R,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
    LeftBracket,
    RightBracket,
}

/// Center the 960 × 600 canvas on the work area, including monitors left of the origin.
pub fn preview_bounds(work: Area, dpi: i32) -> Option<Area> {
    let scale = dpi
        .min(work.w() / 10)
        .min((work.h() as i64 * 96 / 600) as i32);
    if scale <= 0 {
        return None;
    }
    let (w, h) = (10 * scale, (600_i64 * scale as i64 / 96) as i32);
    Some(area(
        work.l + (work.w() - w) / 2,
        work.t + (work.h() - h) / 2,
        w,
        h,
    ))
}

/// Keep each strip outside the recording where possible. At a display edge
/// the caller excludes the overlapping strip from capture instead.
pub fn border_strips(a: Area, screen: Area, edge: i32) -> [Area; 4] {
    let edge = edge.min((a.w().min(a.h()) - 1) / 2).max(1);
    let l = (a.l - edge).max(screen.l);
    let t = (a.t - edge).max(screen.t);
    let r = (a.r + edge).min(screen.r);
    let b = (a.b + edge).min(screen.b);
    [
        area(l, t, r - l, edge),
        area(l, b - edge, r - l, edge),
        area(l, t + edge, edge, b - t - 2 * edge),
        area(r - edge, t + edge, edge, b - t - 2 * edge),
    ]
}

/// Binary corner mask for the floating control bar. Round inward to keep
/// partially covered pixels from producing an opaque fringe.
pub fn mask_corners(pixels: &mut [u32], width: usize, radius: usize, key: u32) {
    if width == 0 || !pixels.len().is_multiple_of(width) {
        return;
    }
    let height = pixels.len() / width;
    let r = radius.min(width / 2).min(height / 2).saturating_sub(1);
    for y in 0..r {
        let inset = r - (y * (2 * r - y)).isqrt();
        for row in [y, height - 1 - y] {
            let line = &mut pixels[row * width..(row + 1) * width];
            line[..inset].fill(key);
            line[width - inset..].fill(key);
        }
    }
}

pub fn controls_position(a: Area, s: Area, d: impl Fn(i32) -> i32) -> (Area, bool) {
    let (w, h, gap) = (d(452), d(32), d(8));
    let x = (a.l + (a.w() - w) / 2).clamp(s.l, (s.r - w).max(s.l));
    let y = (a.t + (a.h() - h) / 2).clamp(s.t, (s.b - h).max(s.t));
    let (x, y, overlap) = if a.t - s.t >= d(48) {
        (x, a.t - gap - h, false)
    } else if s.b - a.b >= gap + h {
        (x, a.b + gap, false)
    } else if s.r - a.r >= w + gap {
        (a.r + gap, y, false)
    } else if a.l - s.l >= w + gap {
        (a.l - gap - w, y, false)
    } else {
        (x, s.t + gap, true)
    };
    (area(x, y, w, h), overlap)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_bar_mask_is_symmetric_and_preserves_content() {
        let mut pixels = vec![0; 452 * 32];
        mask_corners(&mut pixels, 452, 8, 1);
        for (y, inset) in [7, 4, 3, 2, 1, 1, 1, 0].into_iter().enumerate() {
            for row in [y, 31 - y] {
                for x in 0..452 {
                    assert_eq!(
                        pixels[row * 452 + x],
                        u32::from(x < inset || x >= 452 - inset)
                    );
                }
            }
        }
        assert!(pixels[8 * 452..24 * 452].iter().all(|&p| p == 0));
    }
    #[test]
    fn centered_preview_fits_work_area() {
        assert_eq!(
            preview_bounds(area(-1920, 0, 1920, 1080), 144),
            Some(area(-1680, 90, 1440, 900))
        );
        assert_eq!(
            preview_bounds(area(0, 0, 800, 500), 192),
            Some(area(0, 0, 800, 500))
        );
        assert_eq!(
            preview_bounds(area(60, 40, 1800, 1000), 120),
            Some(area(360, 165, 1200, 750))
        );
        assert_eq!(preview_bounds(area(0, 0, 0, 0), 96), None);
    }
    #[test]
    fn strips_cover_only_the_outer_ring() {
        let a = area(-70, -20, 63, 31);
        for edge in [1, 2, 5] {
            let strips = border_strips(a, area(-100, -100, 200, 200), edge);
            for y in a.t - edge..a.b + edge {
                for x in a.l - edge..a.r + edge {
                    let p = crate::model::pt(x, y);
                    assert_eq!(
                        strips.iter().filter(|s| s.contains(p)).count(),
                        usize::from(!a.contains(p))
                    );
                }
            }
        }
    }
    #[test]
    fn recording_edges_fit_inside_the_monitor() {
        let screen = area(-1920, 360, 1920, 1080);
        let [top, bottom, left, right] = border_strips(screen, screen, 3);
        assert_eq!(top, area(-1920, 360, 1920, 3));
        assert_eq!(bottom, area(-1920, 1437, 1920, 3));
        assert_eq!(left, area(-1920, 363, 3, 1074));
        assert_eq!(right, area(-3, 363, 3, 1074));
        let partial = area(-1919, 360, 300, 200);
        let [top, bottom, left, right] = border_strips(partial, screen, 2);
        assert_eq!((left.l, top.t), (-1920, 360));
        assert_eq!((right.l, bottom.t), (partial.r, partial.b));
    }
    #[test]
    fn avoids_selection_when_space_is_available() {
        let screen = area(0, 0, 1280, 900);
        for a in [
            area(30, 80, 800, 600),
            area(40, 0, 1024, 700),
            area(0, 0, 600, 900),
            area(700, 0, 580, 900),
        ] {
            let (r, overlap) = controls_position(a, screen, |v| v);
            assert!(!overlap && (r.r <= a.l || r.l >= a.r || r.b <= a.t || r.t >= a.b));
        }
        assert!(controls_position(screen, screen, |v| v).1);
    }
}
