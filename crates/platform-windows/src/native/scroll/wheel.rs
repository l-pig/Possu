//! Global wheel input must stay over the original pane. Never chase a
//! moving pointer. Only starting or explicitly resuming can set an anchor.
use super::*;
use enigo::{Axis, Enigo, Mouse, Settings};
use winput::{Input, Vk, WheelDirection};

fn busy() -> bool {
    [
        Vk::Control,
        Vk::Shift,
        Vk::Alt,
        Vk::LeftWin,
        Vk::RightWin,
        Vk::MouseLeft,
        Vk::MouseRight,
        Vk::MouseMiddle,
    ]
    .into_iter()
    .any(Vk::is_down)
}

fn allowed(selection: Area, bar: Area, p: Point, focused: bool, same: bool, held: bool) -> bool {
    focused && same && !held && selection.contains(p) && !bar.contains(p)
}

pub(super) struct Wheel {
    input: Option<Enigo>,
    anchor: Option<Target>,
    requested: Option<Point>,
}
impl Wheel {
    pub(super) fn new() -> Self {
        Self {
            input: Enigo::new(&Settings::default()).ok(),
            anchor: None,
            requested: None,
        }
    }
    fn local(&self, origin: Point) -> Option<Point> {
        let (x, y) = self.input.as_ref()?.location().ok()?;
        Some(pt(x - origin.x, y - origin.y))
    }
    pub(super) fn request(&mut self, origin: Point) {
        self.anchor = None;
        self.requested = self.local(origin);
    }
    pub(super) fn arm(&mut self, e: &Editor, bar: Area, window: &ToolWindow, target: Target) {
        let Some(mut p) = self.requested.take() else {
            return;
        };
        if !window.window().has_focus()
            || busy()
            || crate::clipboard::foreground()
                != Some((window.raw() as usize as u64, std::process::id()))
            || self.local(e.origin) != Some(p)
        {
            return;
        }
        let a = e.state.sel;
        if !a.contains(p) || bar.contains(p) {
            p = pt(a.l + a.w() / 2, a.t + a.h() / 2);
            let to = screen_point(p, e.origin);
            if bar.contains(p)
                || !target.matches(p, backend::hit_at(p, e.origin))
                || winput::Mouse::set_position(to.x, to.y).is_err()
            {
                return;
            }
        }
        // A deliberate restart can choose another scroll pane in the same
        // application window. Lock that exact child until the next restart.
        self.anchor = target.anchor(p, backend::hit_at(p, e.origin));
    }
    pub(super) fn ready(&self, e: &Editor, bar: Area, window: &ToolWindow) -> bool {
        let Some(anchor) = self.anchor else {
            return false;
        };
        let Some(p) = self.local(e.origin) else {
            return false;
        };
        allowed(
            e.state.sel,
            bar,
            p,
            window.window().has_focus(),
            anchor.matches(p, backend::hit_at(p, e.origin)),
            busy(),
        )
    }
    pub(super) fn send(&mut self, delta: i16) -> bool {
        // Enigo uses positive lines for down. The stitcher uses signed wheel
        // units, including 1/2 and 1/4 notches for large jumps and rollbacks.
        match delta {
            -120 | 120 => self.input.as_mut().is_some_and(|input| {
                input
                    .scroll(-i32::from(delta) / 120, Axis::Vertical)
                    .is_ok()
            }),
            -60 | -30 | 30 | 60 => {
                winput::send_inputs(&[Input::from_wheel(
                    f32::from(delta) / 120.,
                    WheelDirection::Vertical,
                )]) == 1
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stationary_unobstructed_pointer_can_drive() {
        let a = area(-120, 30, 120, 100);
        let bar = area(-100, 30, 80, 16);
        let p = pt(-77, 54);
        assert!(allowed(a, bar, p, true, true, false));
        for q in [
            pt(-120, 29),
            pt(0, 60),
            pt(-75, 130),
            pt(-121, 60),
            pt(-44, 32),
        ] {
            assert!(!allowed(a, bar, q, true, true, false));
        }
        assert!(!allowed(a, bar, p, false, true, false));
        assert!(!allowed(a, bar, p, true, false, false));
        assert!(!allowed(a, bar, p, true, true, true));
    }
}
