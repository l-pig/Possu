//! Window rectangles are in physical desktop coordinates, front to back.
use crate::model::{Area, Point, pt};
use std::collections::HashMap;

/// Only opaque identifiers and geometry survive the desktop read. Hovering
/// never needs a live window, even if the source application has closed.
pub struct SnapWindow {
    id: usize,
    bounds: Area,
    children: HashMap<usize, Vec<(usize, Area)>>,
}

impl SnapWindow {
    pub fn new(id: usize, bounds: Area) -> Self {
        Self {
            id,
            bounds,
            children: HashMap::new(),
        }
    }

    pub fn id(&self) -> usize {
        self.id
    }

    pub fn contains(&self, point: Point) -> bool {
        self.bounds.contains(point)
    }

    pub fn at(windows: &[Self], cursor: Point, origin: Point) -> Option<(&Self, Point)> {
        let point = pt(
            cursor.x.checked_add(origin.x)?,
            cursor.y.checked_add(origin.y)?,
        );
        windows
            .iter()
            .find(|window| window.contains(point))
            .map(|window| (window, point))
    }

    pub fn add(&mut self, parent: usize, child: usize, bounds: Area) {
        self.children
            .entry(parent)
            .or_default()
            .push((child, bounds));
    }

    /// Clip at every parent. Limit descent even for a stale or cyclic hierarchy.
    pub fn selection(&self, point: Point, origin: Point, desktop: Area) -> Area {
        let (mut id, mut rect) = (self.id, self.bounds);
        for _ in 0..16 {
            let Some(&(child, bounds)) = self
                .children
                .get(&id)
                .and_then(|items| items.iter().find(|(_, a)| a.contains(point)))
            else {
                break;
            };
            if child == id {
                break;
            }
            rect = Area {
                l: rect.l.max(bounds.l),
                t: rect.t.max(bounds.t),
                r: rect.r.min(bounds.r),
                b: rect.b.min(bounds.b),
            };
            id = child;
        }
        let local = |x: i32, y: i32| {
            desktop.clamp(pt(x.saturating_sub(origin.x), y.saturating_sub(origin.y)))
        };
        Area::between(local(rect.l, rect.t), local(rect.r, rect.b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::area;

    #[test]
    fn nested_controls_follow_stacking_order_and_parent_edges() {
        let mut tree = SnapWindow::new(1, area(-2100, 0, 600, 400));
        tree.add(1, 2, area(-1900, 60, 200, 150));
        tree.add(1, 3, area(-2000, 50, 400, 250));
        tree.add(2, 4, area(-1850, 30, 250, 90));
        let hit = |x, y| tree.selection(pt(x, y), pt(-1920, -100), area(0, 0, 4480, 1540));
        assert_eq!(hit(-1800, 70), area(70, 160, 150, 60));
        assert_eq!(hit(-1800, 120), area(20, 160, 200, 150));
        assert_eq!(hit(-1700, 70), area(0, 150, 320, 250));
        assert_eq!(hit(-1550, 120), area(0, 100, 420, 400));
    }

    #[test]
    fn frontmost_match_and_offscreen_fallback() {
        let windows = [
            SnapWindow::new(1, area(-120, 40, 40, 60)),
            SnapWindow::new(2, area(-180, 0, 200, 200)),
        ];
        let hit = |x, y| SnapWindow::at(&windows, pt(x, y), pt(-180, 0)).map(|(w, _)| w.id());
        assert_eq!(hit(60, 40), Some(1));
        assert_eq!(hit(100, 40), Some(2));
        assert_eq!(hit(200, 40), None);
    }

    #[test]
    fn stale_cycle_is_bounded() {
        let bounds = area(0, 0, 80, 60);
        let mut tree = SnapWindow::new(1, bounds);
        tree.add(1, 2, bounds);
        tree.add(2, 1, bounds);
        assert_eq!(tree.selection(pt(1, 1), pt(0, 0), bounds), bounds);
    }
}
