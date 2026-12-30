//! Presentation only. Selection, preview requests and Enter always use Launcher directly.
use super::{El, Launcher, el};
use cpui::{Color, Easing};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Search(usize, usize),
    Preview,
    Browser,
    Clips,
    Transform,
    Settings(usize),
}

struct Scene {
    body: El,
    top: f32,
    width: f32,
}

#[derive(Default)]
pub(super) struct Motion {
    pub settings: super::settings::animation::State,
    page: Option<Page>,
    scene: Option<Scene>,
    outgoing: Option<Scene>,
    size: (f32, f32),
    top: f32,
    switching: bool,
    entered: Duration,
    direction: f32,
    list: Option<(u64, usize)>,
    selected: usize,
    changes: [Option<Duration>; 2],
    fast: bool,
    rows: Vec<Track>,
    pill: Pill,
    from: Pill,
    tabs: bool,
    ms: f32,
    detail_ms: Option<f32>,
    detail_start: Option<Duration>,
    snapshot: Option<El>,
    refresh: bool,
    enabled: bool,
    preview_text: String,
    result_count: usize,
}

impl Page {
    fn same_view(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

const TAB_WIDTHS: [f32; 5] = [100., 100., 100., 114., 128.];
#[derive(Clone, Copy, Default)]
pub(super) struct Pill {
    pub x: f32,
    pub width: f32,
    pub height: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
impl Pill {
    pub fn at(tab: usize) -> Self {
        Self {
            x: TAB_WIDTHS[..tab].iter().sum(),
            width: TAB_WIDTHS[tab],
            height: 32.,
        }
    }
    fn mix(self, b: Self, t: f32) -> Self {
        Self {
            x: lerp(self.x, b.x, t),
            width: lerp(self.width, b.width, t),
            height: lerp(self.height, b.height, t),
        }
    }
    fn slide(self, to: Self, t: f32) -> Self {
        let x = self.x.min(to.x);
        let stretch = Self {
            x,
            width: (self.x + self.width).max(to.x + to.width) - x,
            height: 32. * 0.94,
        };
        let bounce = Self {
            x: to.x + 4. * (to.x - self.x).signum(),
            height: 32. * 1.02,
            ..to
        };
        if t < 0.36 {
            self.mix(stretch, t / 0.36)
        } else if t < 0.78 {
            stretch.mix(bounce, (t - 0.36) / 0.42)
        } else {
            bounce.mix(to, (t - 0.78) / 0.22)
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Row {
    scale: f32,
    alpha: f32,
    pub zoom: f32,
    pub fill: f32,
    pub marker: f32,
    cue: f32,
}

impl Row {
    const OFF: Self = Self {
        scale: 0.985,
        alpha: 0.72,
        zoom: 0.,
        fill: 0.,
        marker: 0.,
        cue: 0.,
    };
    const ON: Self = Self {
        scale: 1.028,
        alpha: 1.,
        zoom: 1.,
        fill: 1.,
        marker: 1.,
        cue: 1.,
    };

    // Tools share the selection transition but have fixed icon sizes at both endpoints.
    pub fn transient(self) -> Self {
        Self {
            scale: self.scale / lerp(Self::OFF.scale, Self::ON.scale, self.zoom),
            zoom: 4. * self.zoom * (1. - self.zoom),
            alpha: 1.,
            ..self
        }
    }

    // Keep layout and scroll positions stable while scaling the clickable row.
    pub fn frame(self, item: El, width: f32, height: f32, p: f32, offset: f32) -> El {
        let scale = lerp(0.96, self.scale, p);
        el().w_full()
            .h(height)
            .opacity(p * self.alpha)
            .transform(
                scale,
                width * (1. - scale) / 2. + offset,
                height * (1. - scale) / 2.,
            )
            .child(item.w(width))
    }

    pub fn icon(self, icon: El, size: f32) -> El {
        let delta = 0.08 * self.zoom;
        let shift = -size * delta / 2.;
        el().size(size, size)
            .transform(1. + delta, shift, shift)
            .child(icon)
    }

    pub fn bar(self, color: Color) -> El {
        el().size(3., 34.).center().child(
            el().size(2. + self.marker, 34. * (0.85 + 0.15 * self.marker))
                .radius(2.)
                .fill(color.alpha(self.marker)),
        )
    }

    pub fn hint(self, key: El) -> El {
        key.opacity(self.cue).offset(4. * (1. - self.cue), 0.)
    }
}

struct Track {
    pos: usize,
    from: Row,
    value: Row,
    start: Duration,
    fast: bool,
}

fn ease(ms: f32, duration: f32) -> f32 {
    Easing::CubicBezier(0.22, 1., 0.36, 1.).at((ms / duration).min(1.))
}

impl Motion {
    pub fn row(&self, pos: usize) -> Row {
        self.rows
            .iter()
            .find(|r| r.pos == pos)
            .map_or(Row::OFF, |r| r.value)
    }

    pub fn pill(&self) -> Pill {
        self.pill
    }

    pub fn item(&self, pos: usize, s: &Launcher, height: f32, item: El) -> El {
        let r = self.row(pos);
        // Exclude the window border and 16 px of list inset on both sides.
        // CPUI scales fixed children. A fill child would shift without widening.
        let width = if s.preview {
            393.
        } else {
            s.page_size().0 - 2.
        } - 32.;
        // Cap the stagger at the first viewport, so a long list remains scrollable.
        let p = if self.tabs {
            let elapsed = self.ms - 165. - 45. * pos.min(7) as f32;
            Easing::CubicBezier(0.16, 1., 0.3, 1.).at((elapsed / 360.).clamp(0., 1.))
        } else {
            1.
        };
        r.frame(
            item.key(format!("result-{pos}")),
            width,
            height,
            p,
            38. * self.direction * (1. - p),
        )
    }

    // Keep only one inert view, shared by mutually exclusive search and preview modes.
    pub fn content(&mut self, view: El, preview: bool) -> El {
        if !self.enabled {
            return view;
        }
        if preview {
            if let Some(ms) = self.detail_ms {
                let exiting = ms < 180.;
                let alpha = if exiting {
                    1. - Easing::CubicBezier(0., 0., 0.58, 1.).at(ms / 180.)
                } else {
                    ease(ms - 180., 300.)
                };
                let scale = 0.97 + alpha * 0.03;
                if !exiting && self.refresh {
                    self.snapshot = Some(view.still());
                    self.refresh = false;
                }
                let body = if exiting {
                    self.snapshot.as_ref().map(El::still).unwrap_or(view)
                } else {
                    view
                };
                return body.opacity(alpha).transform(
                    scale,
                    226. * (1. - scale),
                    92. * (1. - scale),
                );
            }
        } else if self.tabs
            && self.ms < 165.
            && let Some(old) = &self.snapshot
        {
            let p = Easing::CubicBezier(0.4, 0., 1., 1.).at(self.ms / 165.);
            let k = 1. - 0.025 * p;
            return el()
                .w_full()
                .grow(1.)
                .opacity(1. - p)
                .transform(
                    k,
                    339. * (1. - k) - 32. * self.direction * p,
                    160. * (1. - k),
                )
                .child(old.still());
        }
        if self.refresh && (!self.tabs || self.ms >= 165.) {
            self.snapshot = Some(view.still());
            self.refresh = false;
        }
        view
    }

    #[cfg(feature = "visual-test")]
    pub fn switching(&self) -> bool {
        self.switching
    }
    pub fn fast(&self) -> bool {
        self.fast
    }

    // Keep the search field out of the animated layer. The snapshot carries no
    // callbacks, so Enter and clicks always resolve against the destination.
    pub fn scene(&mut self, view: El) -> El {
        let mut frame = el().w_full().grow(1.).clip_rounded(0.);
        if self.enabled {
            self.scene = Some(Scene {
                body: el().size(self.size.0, self.size.1).child(view.still()),
                width: self.size.0,
                top: self.top,
            });
        }
        if !self.switching {
            return frame.child(view);
        }
        let p = Easing::CubicBezier(0.16, 1., 0.3, 1.).at((self.ms - 30.) / 130.);
        frame = frame.child(view.offset(self.direction * 12. * (1. - p), 0.).opacity(p));
        // Keep the old page at its original screen position across a centred
        // width change. Clip any old toolbar above the new input field.
        if let Some(old) = &self.outgoing {
            frame = frame.child(
                el().absolute()
                    .top(old.top - self.top)
                    .left((self.size.0 - old.width) * 0.5)
                    .opacity(1. - self.ms / 70.)
                    .child(old.body.still()),
            );
        }
        frame
    }

    pub fn update(&mut self, s: &Launcher, ui: &mut cpui::Ui, enabled: bool) {
        let now = ui.elapsed();
        let page = if let Some(i) = s.settings {
            Page::Settings(i)
        } else if s.transform.is_some() {
            Page::Transform
        } else if s.clips.active {
            Page::Clips
        } else if s.browser.is_some() {
            Page::Browser
        } else if s.preview {
            Page::Preview
        } else {
            Page::Search(s.tab, s.page)
        };
        let (width, height) = s.page_size();
        let top = match page {
            Page::Settings(_) => 0.,
            Page::Browser => 59.,
            Page::Preview => 51.,
            _ => 57.,
        };
        self.size = (width, height - top);
        self.top = top;
        self.enabled = enabled;
        let changed = self.page != Some(page);
        if changed && !matches!(page, Page::Settings(_)) {
            self.settings = Default::default();
        }
        if changed || !enabled {
            self.switching = enabled && self.page.is_some_and(|old| !old.same_view(page));
            self.outgoing = self.scene.take().filter(|_| self.switching);
            self.tabs = enabled
                && matches!(
                    (self.page, page),
                    (Some(Page::Search(a, _)), Page::Search(b, _)) if a != b
                );
            self.from = self.pill;
            if !self.tabs {
                self.snapshot = None;
            }
            self.detail_start = None;
            self.refresh = true;
            self.direction = match (self.page.filter(|_| enabled), page) {
                (None, _) => 0.,
                (Some(Page::Search(a, b)), Page::Search(c, d)) if (a, b) < (c, d) => 1.,
                (_, Page::Search(..)) | (Some(Page::Settings(_)), _) => -1.,
                _ => 1.,
            };
            self.page = Some(page);
            self.entered = now;
            self.list = None;
        }
        let (list, selected) = match page {
            Page::Clips => s.clips.motion_state(),
            Page::Transform => s.transform.as_ref().unwrap().motion_state(),
            _ => ((s.seq, s.command_count()), s.selected),
        };
        if self.list != Some(list) && !changed {
            self.tabs = false;
            self.detail_start = None;
        }
        if self.list != Some(list) || self.result_count != s.hits.len() {
            self.result_count = s.hits.len();
            self.refresh = true;
        }
        if page == Page::Preview && self.preview_text != s.excerpt {
            self.preview_text.clone_from(&s.excerpt);
            self.refresh = true;
        }
        if self.list != Some(list) || !enabled {
            self.list = Some(list);
            self.selected = selected;
            self.changes = [None; 2];
            self.fast = false;
            self.rows.clear();
            self.rows.push(Track {
                pos: selected,
                from: Row::ON,
                value: Row::ON,
                start: now,
                fast: self.fast,
            });
        } else {
            if self.selected != selected {
                self.refresh = true;
                if page == Page::Preview && self.detail_ms.is_none_or(|ms| ms >= 180.) {
                    self.detail_start = Some(now);
                }
                self.tabs = false;
            }
            let was_moving = self.rows.len() > 1;
            if self.advance(selected, now) {
                ui.request_repaint();
            } else if was_moving {
                self.refresh = true;
            }
        }
        self.detail_ms = self
            .detail_start
            .map(|t| now.saturating_sub(t).as_secs_f32() * 1000.)
            .filter(|&ms| ms < 480.);
        if self.detail_ms.is_some() {
            ui.request_repaint();
        } else {
            self.detail_start = None;
        }
        let ms = now.saturating_sub(self.entered).as_secs_f32() * 1000.;
        self.ms = ms;
        if ms >= 70. {
            self.outgoing = None;
        }
        if self.switching {
            self.switching = ms < 160.;
            if self.switching {
                ui.request_repaint();
            }
        }
        self.pill = Pill::at(s.tab);
        if self.tabs {
            if ms < 440. {
                self.pill = self.from.slide(self.pill, ease(ms, 440.));
            }
            self.tabs = ms
                < 525. + 45. * (s.hits.len() + s.command_count()).saturating_sub(1).min(7) as f32;
            self.refresh = true;
            if self.tabs {
                ui.request_repaint();
            }
            return;
        }
        if matches!(page, Page::Settings(_)) {
            self.settings.update(s, ms, changed, enabled, ui);
        }
    }

    fn advance(&mut self, selected: usize, now: Duration) -> bool {
        // Retarget from the last rendered values, including when reversing mid-flight.
        if selected != self.selected {
            self.fast =
                self.changes[0].is_some_and(|t| now.saturating_sub(t) <= Duration::from_millis(60));
            self.changes = [self.changes[1], Some(now)];
            let previous = self.selected;
            self.selected = selected;
            for row in &mut self.rows {
                if row.pos == selected || row.pos == previous || (self.fast && !row.fast) {
                    row.fast = self.fast;
                    row.from = row.value;
                    row.start = now;
                }
            }
            if !self.rows.iter().any(|r| r.pos == selected) {
                self.rows.push(Track {
                    pos: selected,
                    from: Row {
                        alpha: 0.65,
                        scale: 0.97,
                        ..Row::OFF
                    },
                    value: Row::OFF,
                    start: now,
                    fast: self.fast,
                });
            }
        }
        let mut moving = false;
        self.rows.retain_mut(|row| {
            let active = row.pos == selected;
            let ms = now.saturating_sub(row.start).as_secs_f32() * 1000.;
            let target = if active { 1. } else { 0. };
            let mix = |from: f32, duration| {
                let p = if row.fast {
                    (ms / 45.).min(1.)
                } else {
                    ease(ms, duration)
                };
                from + (target - from) * p
            };
            let progress = if row.fast {
                (ms / 45.).min(1.)
            } else if active {
                ease(ms, 380.)
            } else {
                Easing::CubicBezier(0., 0., 0.58, 1.).at((ms / 260.).min(1.))
            };
            let scale = if active && !row.fast && row.from.scale != Row::ON.scale {
                if progress < 0.65 {
                    lerp(row.from.scale, 1.038, progress / 0.65)
                } else {
                    lerp(1.038, 1.028, (progress - 0.65) / 0.35)
                }
            } else {
                lerp(row.from.scale, if active { 1.028 } else { 0.985 }, progress)
            };
            row.value = Row {
                scale,
                alpha: lerp(
                    row.from.alpha,
                    if active { 1. } else { 0.72 },
                    if active {
                        (progress / 0.65).min(1.)
                    } else {
                        progress
                    },
                ),
                zoom: mix(row.from.zoom, 120.),
                fill: mix(row.from.fill, 90.),
                marker: mix(row.from.marker, 110.),
                cue: mix(row.from.cue, 100.),
            };
            let running = progress < 1.
                && (row.from.zoom != target
                    || row.from.scale
                        != if active {
                            Row::ON.scale
                        } else {
                            Row::OFF.scale
                        });
            moving |= running;
            active || running
        });
        if !moving {
            self.fast = false;
        }
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::Row;

    #[test]
    fn tool_icons_return_to_design_size_in_both_states() {
        for state in [Row::OFF, Row::ON] {
            let row = state.transient();
            assert_eq!(row.scale, 1.);
            assert_eq!(row.zoom, 0.);
            assert_eq!(row.alpha, 1.);
        }
        assert!(
            Row {
                zoom: 0.5,
                ..Row::OFF
            }
            .transient()
            .zoom
                > 0.
        );
    }
}
