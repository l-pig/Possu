//! Scroll only inside the window selected in the original desktop snapshot.
//! A window may contain multiple independently scrolling panes.
use crate::model::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub window: usize,
    pub pane: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    point: Point,
    hit: Hit,
}

impl Target {
    pub fn select(
        point: Point,
        hit: Option<Hit>,
        mut known: impl Iterator<Item = usize>,
    ) -> Option<Self> {
        let hit = hit?;
        (hit.window != 0 && hit.pane != 0 && known.any(|id| id == hit.window))
            .then_some(Self { point, hit })
    }

    /// Only a deliberate start or resume may select a sibling pane.
    pub fn anchor(self, point: Point, hit: Option<Hit>) -> Option<Self> {
        let hit = hit?;
        (hit.window == self.hit.window && hit.pane != 0).then_some(Self { point, hit })
    }

    pub fn matches(self, point: Point, hit: Option<Hit>) -> bool {
        self.point == point && hit == Some(self.hit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::pt;

    #[test]
    fn reject_unknown_desktop_overlay_and_missing_hits() {
        let p = pt(-800, 40);
        for hit in [
            None,
            Some(Hit { window: 0, pane: 1 }),
            Some(Hit { window: 7, pane: 0 }),
            Some(Hit { window: 9, pane: 9 }),
        ] {
            assert!(Target::select(p, hit, [0, 7].into_iter()).is_none());
        }
    }

    #[test]
    fn only_explicit_resume_can_switch_panes_in_the_same_window() {
        let p = pt(-800, 40);
        let q = pt(-801, 40);
        let left = Some(Hit {
            window: 7,
            pane: 10,
        });
        let right = Some(Hit {
            window: 7,
            pane: 11,
        });
        let other = Some(Hit {
            window: 8,
            pane: 10,
        });
        let center = Target::select(p, left, [7, 8].into_iter()).unwrap();
        assert!(center.matches(p, left));
        assert!(!center.matches(p, right));
        assert!(!center.matches(q, left));
        assert!(!center.matches(p, None));
        assert!(!center.matches(p, other));
        assert!(center.anchor(q, other).is_none());
        let anchor = center.anchor(q, right).unwrap();
        assert!(anchor.matches(q, right));
        assert!(!anchor.matches(q, left));
        assert!(!anchor.matches(q, None));
    }
}
