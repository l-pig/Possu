//! Stabilize unpressurized ink without changing the raw path used for editing.
use super::{Mark, Progress};
use zeno::Vector;

#[derive(Clone, Copy, Default)]
pub(super) struct Filter {
    position: Vector,
    velocity: Vector,
    pressure: f32,
    tangent: Vector,
    width: f32,
}

// Limit the prediction and spline handles to the segment's bounding box.
fn bounded(v: Vector, span: Vector) -> Vector {
    Vector::new(
        v.x.clamp(span.x.min(0.), span.x.max(0.)),
        v.y.clamp(span.y.min(0.), span.y.max(0.)),
    )
}

fn alpha(hz: f32, ms: f32) -> f32 {
    let t = std::f32::consts::TAU * hz * ms * 0.001;
    t / (1. + t)
}

// The last three segments depend on the next input and the release taper.
// Keep a filter checkpoint just before them so Preview only replays that tail.
const TAIL: usize = 3;

pub(super) fn stamps(m: &Mark, state: &mut Progress, mut stamp: impl FnMut(f32, f32, f32, bool)) {
    let scale = m.dpi as f32 / 96.;
    let (lo, hi) = m.limits();
    let point = |i: usize| Vector::from((m.path[i].x, m.path[i].y));
    let time = |i: usize| m.samples[i].input.time_ms;
    let last = m.path.len() - 1;
    let fixed = m.path.len().saturating_sub(TAIL);
    let mut f = state.mouse;
    for i in state.count.saturating_sub(TAIL)..=last {
        let raw = point(i);
        let mut sample = m.samples[i];
        let mut pos = raw;
        let mut corner = false;
        if i > 0 {
            let dt = time(i).wrapping_sub(time(i - 1)).max(1) as f32;
            let delta = raw - point(i - 1);
            // One Euro: estimate velocity in logical pixels/second, then
            // raise the cutoff on fast sweeps so the nib can catch up.
            let start = i.saturating_sub(3);
            let duration = time(i).wrapping_sub(time(start)).max(1) as f32;
            let speed = (raw - point(start)) * (1000. / (scale * duration));
            f.velocity = f.velocity + (speed - f.velocity) * alpha(1., dt);
            let v = f.velocity.length();
            sample.speed = Some(speed.length() / 1000.);
            if i < last && last >= TAIL {
                // Compare directions across several pixels, not single-pixel jitter.
                let a = raw - point(i.saturating_sub(5));
                let b = point((i + 2).min(last)) - raw;
                // Interior angle below 105 degrees (direction change above 75).
                let len = a.length() * b.length();
                corner = a.length() >= 5. * scale
                    && b.length() >= 3. * scale
                    && a.dot(b) < 0.258819 * len
                    && delta.length() < 0.35 * dt * scale
                    && delta.dot(a) >= 0.
                    && (point(i + 1) - raw).dot(b) >= 0.;
                if !corner {
                    // Use the provisional points to suppress jitter in the lag limit too.
                    // Never average across a gap in a sparse stroke.
                    let radius = i.min(last - i).min(2);
                    let mut sum = raw;
                    let mut count = 1;
                    for j in 1..=radius {
                        let (left, right) = (point(i - j), point(i + j));
                        if (left - raw).length().max((right - raw).length()) > 12. * scale {
                            break;
                        }
                        sum = sum + left + right;
                        count += 2;
                    }
                    let target = sum / count as f32;
                    let gain = alpha(1.2 + 0.015 * v, dt);
                    let predicted = f.position
                        + bounded(f.velocity * (dt * scale * 0.001), target - f.position);
                    let filtered = predicted + (target - predicted) * gain;
                    // Bound lag on short hooks and converge to the exact release point.
                    let lag = target - filtered;
                    let limit = scale * (2. * (last - i) as f32).min(5.);
                    pos = filtered + lag * (1. - limit / lag.length().max(limit));
                }
            }
        }
        f.pressure = sample.pressure(false, m.flex, f.pressure);
        let mut width = (lo + (hi - lo) * f.pressure.powf(1.25)) * scale;
        let age = time(i).wrapping_sub(time(0));
        if age < 16 {
            width *= 0.85 + 0.15 * age as f32 / 16.;
        }
        let tip = i >= fixed;
        if i > 0 && tip && last >= TAIL {
            width *= 0.25 + 0.25 * (last - i) as f32;
        }
        if i == 0 {
            stamp(pos.x, pos.y, width, tip);
        } else {
            let chord = pos - f.position;
            let span = chord.length();
            let next = if corner {
                Vector::default()
            } else if i == last {
                chord
            } else {
                (point(i + 1) - f.position) * 0.5
            };
            // Cubic Hermite form of Catmull-Rom. Limit control points on
            // unevenly spaced events to keep the stroke within its raw bounds.
            let a = bounded(if i == 1 { chord } else { f.tangent }, chord * 2.);
            let b = bounded(next, chord * 2.);
            let spacing = (0.75 * scale).min(width.min(f.width) * 0.6).max(0.25);
            let sparse = span > 12. * scale;
            let steps = ((if sparse { 2. * span } else { span }) / spacing)
                .ceil()
                .max(1.) as usize;
            for j in 1..=steps {
                let t = j as f32 / steps as f32;
                let u = 1. - t;
                let p = if sparse {
                    f.position + chord * (t * t * (3. - 2. * t)) + (a * u - b * t) * (t * u)
                } else {
                    f.position + chord * t
                };
                stamp(p.x, p.y, f.width + (width - f.width) * t, tip);
            }
            f.tangent = next;
        }
        f.position = pos;
        f.width = width;
        if i + 1 == fixed {
            state.mouse = f;
        }
    }
    state.count = m.path.len();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        brush::Input,
        model::{Tool, pt},
    };

    #[test]
    fn slow_writing_rejects_jitter_and_lands_on_the_pointer() {
        for scale in [1, 2, 3] {
            let mut m = Mark::new(Tool::Pen, pt(0, 0), 0, 4);
            m.dpi = 96 * scale;
            m.start_brush(Input::default(), 10);
            for i in 1..=60 {
                let y = if i == 60 {
                    0
                } else {
                    [-2, 1, 2, -1][i as usize % 4]
                };
                m.brush_to(
                    pt(2 * i * scale, y * scale),
                    Input {
                        time_ms: i as u32 * 10,
                        ..Default::default()
                    },
                );
            }
            let mut peak = 0_f32;
            let mut end = (0., 0.);
            m.stamps(&mut Progress::default(), |x, y, _, _| {
                if (20. * scale as f32..100. * scale as f32).contains(&x) {
                    peak = peak.max(y.abs());
                }
                end = (x, y);
            });
            assert!(peak < scale as f32, "peak {peak}");
            assert_eq!(end, (120. * scale as f32, 0.));
        }
    }

    #[test]
    fn corner_dot_and_fast_flick() {
        let mut m = Mark::new(Tool::Pen, pt(0, 0), 0, 2);
        m.start_brush(Input::default(), 10);
        assert!(m.brush_hit(m.start));
        for (x, y, t) in [
            (6, 0, 30),
            (12, 0, 60),
            (12, 6, 90),
            (12, 12, 120),
            (80, 64, 125),
            (200, 65, 130),
        ] {
            m.brush_to(
                pt(x, y),
                Input {
                    time_ms: t,
                    ..Default::default()
                },
            );
        }
        let mut turn = false;
        let mut last = Vector::default();
        m.stamps(&mut Progress::default(), |x, y, w, _| {
            turn |= x == 12. && y == 0.;
            let p = Vector::new(x, y);
            assert!(p.distance_to(last) <= w.max(0.5) + 0.01);
            last = p;
        });
        assert!(turn);
        assert_eq!(last, Vector::new(200., 65.));
    }
}
