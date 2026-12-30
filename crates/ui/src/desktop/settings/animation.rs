//! Stitch node_5291668819717076753 for controls, node_13931588578901872617 for tab changes.
use super::*;
use cpui::Easing;

const SLIDE: Easing = Easing::CubicBezier(0.22, 1., 0.36, 1.);
const ENTER: Easing = Easing::CubicBezier(0.16, 1., 0.3, 1.);
const FADE: Easing = Easing::CubicBezier(0.25, 0.1, 0.25, 1.);

#[derive(Default, Clone, Copy)]
struct Change {
    to: bool,
    from: f32,
    value: f32,
    start: f32,
}

impl Change {
    fn update(&mut self, target: bool, ms: f32, duration: f32, reset: bool) -> bool {
        if reset {
            self.to = target;
            self.start = ms - duration;
            self.from = target as u8 as f32;
        } else if target != self.to {
            self.from = self.value;
            self.start = ms;
            self.to = target;
        }
        let elapsed = ms - self.start;
        self.value = self.from + (self.to as u8 as f32 - self.from) * SLIDE.at(elapsed / duration);
        elapsed < duration
    }
}

#[derive(Default)]
pub(in crate::desktop) struct State {
    ms: f32,
    toggles: Vec<Change>,
    density: Change,
    theme: usize,
    old_theme: Option<usize>,
    theme_start: f32,
    colors: Option<Theme>,
    old_colors: Option<Theme>,
    color_start: f32,
    pub(super) enabled: bool,
    entering: bool,
    current: Option<usize>,
    from: Option<usize>,
    previous: Option<(El, El)>,
    latest: Option<(El, El)>,
    raster: Option<super::transition::Raster>,
    dpi: f32,
    hover: [Change; NAV.len()],
    pending: std::cell::Cell<bool>,
}

impl State {
    pub(in crate::desktop) fn update(
        &mut self,
        s: &Launcher,
        ms: f32,
        changed: bool,
        enabled: bool,
        ui: &mut cpui::Ui,
    ) {
        let reset = changed || !enabled || !self.enabled;
        self.enabled = enabled;
        self.ms = ms;
        self.dpi = ui.scale_factor();
        if changed || !enabled {
            self.from = self.current.filter(|_| enabled && changed);
            self.current = s.settings;
            self.previous = self.latest.take().filter(|_| self.from.is_some());
        }
        if ms >= 240. || self.from.is_none() {
            self.previous = None;
            self.raster = None;
        }
        if self.from.is_some() && ms < 630. {
            ui.request_repaint();
        }
        if reset {
            self.entering = changed && enabled;
        }
        // Each section owns its controls. Never carry an in-flight toggle to another page.
        if changed {
            self.toggles.clear();
        }
        let mut moving = false;
        let now = ui.elapsed().as_secs_f32() * 1000.;
        for (id, _) in NAV {
            let hovered = self.current != Some(id)
                && ui.pointer().is_some_and(|(x, y)| {
                    (NAV_PAD..SIDEBAR - 1. - NAV_PAD).contains(&x)
                        && (0.0..NAV_HEIGHT)
                            .contains(&(y - BAR_HEIGHT - NAV_TOP - Self::position(id)))
                });
            let track = &mut self.hover[id];
            moving |= track.update(hovered, now, 140., !enabled);
            track.value = track.from
                + (track.to as u8 as f32 - track.from) * FADE.at((now - track.start) / 140.);
        }
        let mut count = 0;
        let mut toggle = |target| {
            let new = count == self.toggles.len();
            if new {
                self.toggles.push(Change::default());
            }
            moving |= self.toggles[count].update(target, ms, 300., reset || new);
            count += 1;
        };
        let p = &s.prefs;
        match s.settings {
            Some(1) => {
                toggle(!p.manual);
                for path in s.index_locations() {
                    toggle(!p.disabled.contains(path));
                }
            }
            Some(2) => {
                for &disabled in &p.disabled_keys {
                    toggle(!disabled)
                }
            }
            Some(0) => {
                for target in [
                    s.login,
                    s.tray.is_some(),
                    p.hide_blur,
                    p.keep_query,
                    p.learning != learning::Mode::Off,
                ] {
                    toggle(target)
                }
            }
            Some(4) => {
                for target in [
                    p.low_memory,
                    p.standby,
                    if s.low_memory && !p.manual {
                        p.release_search
                    } else {
                        p.unload_idle
                    },
                ] {
                    toggle(target)
                }
            }
            _ => {}
        }
        self.toggles.truncate(count);
        self.pending.set(false);
        moving |= self.density.update(p.compact, ms, 340., reset);
        if reset {
            self.colors = None;
            self.old_colors = None;
            self.theme_start = ms - 320.;
            self.old_theme = None;
        } else if self.theme != p.theme {
            self.old_theme = Some(self.theme);
            self.theme_start = ms;
        }
        self.theme = p.theme;
        if enabled && (moving || ms - self.theme_start < 320.) {
            ui.request_repaint();
        }
    }

    pub(in crate::desktop) fn needs_frame(&self) -> bool {
        self.pending.get() || self.old_colors.is_some()
    }

    pub(in crate::desktop) fn palette(&mut self, mut t: Theme) -> Theme {
        if let Some(last) = self.colors
            && t.dark != last.dark
        {
            self.old_colors = Some(last);
            self.color_start = self.ms;
        }
        if let Some(old) = self.old_colors {
            let ms = self.ms - self.color_start;
            let bg = FADE.at(ms / 350.);
            let fg = FADE.at(ms / 250.);
            t.bg = old.bg.mix(t.bg, bg);
            t.panel = old.panel.mix(t.panel, FADE.at(ms / 300.));
            t.line = old.line.mix(t.line, FADE.at(ms / 300.));
            t.ink = old.ink.mix(t.ink, fg);
            t.sub = old.sub.mix(t.sub, fg);
            t.accent = old.accent.mix(t.accent, fg);
            t.selected = old.selected.mix(t.selected, bg);
            if ms >= 350. {
                self.old_colors = None;
            }
        }
        self.colors = Some(t);
        t
    }

    fn entrance(&self, delay: f32, duration: f32) -> f32 {
        if self.entering && self.ms < delay + duration {
            self.pending.set(true);
            ENTER.at((self.ms - delay) / duration)
        } else {
            1.
        }
    }
    pub(super) fn header(&mut self, view: El) -> El {
        self.latest = Some((view.still(), el()));
        if self.from.is_some() {
            if self.ms < 150.
                && let Some((old, _)) = &self.previous
            {
                let p = Easing::CubicBezier(0.42, 0., 1., 1.).at(self.ms / 150.);
                return old
                    .still()
                    .opacity(1. - p)
                    .offset(0., -10. * self.direction() * p);
            }
            let p = ENTER.at((self.ms - 150.) / 280.);
            return view
                .opacity(p)
                .offset(0., 12. * self.direction() * (1. - p));
        }
        let p = self.entrance(0., 320.);
        view.opacity(p).offset(0., 14. * (1. - p))
    }
    pub(super) fn group(&self, idx: usize, view: El) -> El {
        if self.from.is_some() {
            let p = ENTER.at((self.ms - 110. - 70. * idx as f32) / 380.);
            return el()
                .w_full()
                .opacity(p)
                .offset(0., 16. * self.direction() * (1. - p))
                .child(view.w(PANE_WIDTH));
        }
        let p = self.entrance(65. + 95. * idx as f32, 400.);
        let scale = 0.975 + 0.025 * p;
        // Fixed width of the content pane, while the scroll viewport stays stationary.
        el().w_full()
            .opacity(p)
            .offset(0., 26. * (1. - p))
            .transform(scale, PANE_WIDTH * 0.5 * (1. - scale), 0.)
            .child(view.w(PANE_WIDTH))
    }
    pub(super) fn row(&self, group: usize, idx: usize, view: El) -> El {
        if self.from.is_some() {
            return view;
        }
        // Long lists must be ready when the user scrolls past the first viewport.
        let p = self.entrance(110. + 95. * group as f32 + 42. * idx.min(7) as f32, 340.);
        view.offset(0., 14. * (1. - p)).opacity(p)
    }
    pub(super) fn line(&self, group: usize, idx: usize, t: Theme) -> El {
        let density = self.density;
        let compact = density.from
            + (density.to as u8 as f32 - density.from) * SLIDE.at((self.ms - density.start) / 280.);
        let height = 62. - 8. * compact;
        self.row(group, idx, line(t).h(height))
    }
    pub(super) fn toggle(
        &self,
        t: Theme,
        idx: usize,
        f: impl Fn(&mut Launcher, &mut Tx) + 'static,
    ) -> El {
        let track = self.toggles[idx];
        let p = if track.to {
            track.value
        } else {
            1. - track.value
        };
        let (start, mid, over, end) = if track.to {
            (0., 6., 22., 20.)
        } else {
            (20., 9., -2., 0.)
        };
        let (x, width) = if p < 0.4 {
            let k = p / 0.4;
            (start + (mid - start) * k, 16. + 7. * k)
        } else if p < 0.8 {
            let k = (p - 0.4) / 0.4;
            (mid + (over - mid) * k, 23. - 7. * k)
        } else {
            (over + (end - over) * (p - 0.8) / 0.2, 16.)
        };
        let fade = FADE.at((self.ms - track.start) / 260.);
        let amount = track.from + (track.to as u8 as f32 - track.from) * fade;
        let color = (if t.dark {
            t.sub.alpha(0.55)
        } else {
            rgb(0xcbd5e1)
        })
        .mix(rgb(brand::BRAND), amount);
        el().key(format!("setting-toggle-{idx}"))
            .size(44., 40.)
            .center()
            .child(
                el().size(42., 22.).radius(11.).fill(color).child(
                    el().absolute()
                        .top(3.)
                        .left(3. + x)
                        .size(width, 16.)
                        .radius(8.)
                        .fill(rgb(0xffffff)),
                ),
            )
            .on_press(f)
    }
    pub(super) fn segment_label(&self, side: usize, name: &str, t: Theme) -> El {
        let change = self.density;
        let fade = FADE.at((self.ms - change.start) / 200.);
        let right = change.from + (change.to as u8 as f32 - change.from) * fade;
        let active = if side == 1 { right } else { 1. - right };
        label(
            name,
            12.,
            if side == change.to as usize {
                600.
            } else {
                500.
            },
            t.sub.mix(t.ink, active),
        )
    }
    pub(super) fn segment(&self, t: Theme) -> El {
        let change = self.density;
        let p = if change.to {
            change.value
        } else {
            1. - change.value
        };
        let total = 96.;
        let w = if p < 0.38 {
            48. + 48. * p / 0.38
        } else {
            total - 48. * (p - 0.38) / 0.62
        };
        let x = if change.to == (p < 0.38) {
            0.
        } else {
            total - w
        };
        el().absolute()
            .top(3.)
            .left(3. + x)
            .size(w, 28.)
            .radius(5.)
            .fill(t.panel)
    }

    pub(super) fn border(&self, i: usize, t: Theme) -> Color {
        let p = FADE.at((self.ms - self.theme_start) / 220.);
        if self.theme == i {
            t.line.mix(rgb(brand::BRAND), p)
        } else if self.old_theme == Some(i) {
            rgb(brand::BRAND).mix(t.line, p)
        } else {
            t.line
        }
    }
    pub(super) fn theme_card(&self, i: usize, card: El) -> El {
        let p = if i == self.theme {
            SLIDE.at((self.ms - self.theme_start) / 320.)
        } else {
            1.
        };
        let scale = if p < 0.55 {
            0.96 + 0.07 * p / 0.55
        } else {
            1.03 - 0.03 * (p - 0.55) / 0.45
        };
        el().key(format!("setting-theme-{i}"))
            .size(THEME_WIDTH, 104.)
            .hover_lift(i != self.theme && self.enabled)
            .transform(scale, THEME_WIDTH * 0.5 * (1. - scale), 52. * (1. - scale))
            .child(card)
    }
    pub(super) fn check(&self, i: usize, t: Theme) -> El {
        let ms = self.ms - self.theme_start;
        let active = i == self.theme;
        if !active && (self.old_theme != Some(i) || ms >= 200.) {
            return el().size(17., 17.);
        }
        let bounce = Easing::CubicBezier(0.34, 1.56, 0.64, 1.).at(ms / 300.);
        let k = if active {
            0.5 + 0.5 * bounce
        } else {
            1. - 0.5 * bounce
        };
        let alpha = FADE.at(ms / 200.);
        el().size(17., 17.)
            .opacity(if active { alpha } else { 1. - alpha })
            .transform(k, 8.5 * (1. - k), 8.5 * (1. - k))
            .child(icon(&CHECK_CIRCLE, 17.).color(t.accent))
    }
}

impl State {
    fn position(i: usize) -> f32 {
        NAV.iter().position(|(id, _)| *id == i).unwrap() as f32 * (NAV_HEIGHT + NAV_GAP)
    }
    fn direction(&self) -> f32 {
        (Self::position(self.current.unwrap()) - Self::position(self.from.unwrap())).signum()
    }
    pub(super) fn indicator(&self, t: Theme) -> El {
        let to = Self::position(self.current.unwrap());
        let from = self.from.map(Self::position).unwrap_or(to);
        let p = SLIDE.at(self.ms / 420.);
        let min = from.min(to);
        let span = (to - from).abs();
        let over = to + 4. * (to - from).signum();
        let (y, height) = if from == to || self.ms >= 420. {
            (to, NAV_HEIGHT)
        } else if p < 0.36 {
            let f = p / 0.36;
            (from + (min - from) * f, NAV_HEIGHT + span * f)
        } else if p < 0.78 {
            let f = (p - 0.36) / 0.42;
            (min + (over - min) * f, NAV_HEIGHT + span * (1. - f))
        } else {
            (over + (to - over) * (p - 0.78) / 0.22, NAV_HEIGHT)
        };
        el().absolute()
            .top(y)
            .left(0.)
            .w_full()
            .h(height)
            .radius(NAV_RADIUS)
            .fill(t.panel)
            .shadow(3., 1., rgb(0x0f172a).alpha(0.06))
            .child(
                el().absolute()
                    .top(8.)
                    .left(0.)
                    .size(3., height - 16.)
                    .radius(2.)
                    .fill(rgb(brand::BRAND)),
            )
    }
    pub(super) fn nav_hover(&self, id: usize, t: Theme) -> Color {
        t.panel.alpha(if Some(id) == self.current {
            0.
        } else {
            0.65 * self.hover[id].value
        })
    }
    pub(super) fn nav_icon(&self, id: usize, t: Theme) -> (Color, f32, f32) {
        let active = (self.current == Some(id)) as u8 as f32;
        let old = (self.from.or(self.current) == Some(id)) as u8 as f32;
        let amount = old + (active - old) * FADE.at(self.ms / 200.);
        let scale =
            old + (active - old) * Easing::CubicBezier(0.34, 1.56, 0.64, 1.).at(self.ms / 250.);
        (
            t.sub.mix(t.ink, self.hover[id].value).mix(t.accent, amount),
            1. + 0.08 * scale,
            0.8 + 0.2 * amount,
        )
    }
    pub(super) fn content(&mut self, view: El, t: Theme) -> El {
        if self.enabled
            && let Some((_, page)) = &mut self.latest
        {
            *page = view.still();
        }
        let mut stack = el().w_full().grow(1.).clip_rounded(0.);
        if self.from.is_none() || self.ms >= 480. {
            return stack.child(view);
        }
        let dir = self.direction();
        let enter = ENTER.at((self.ms - 60.) / 420.);
        let exit = Easing::CubicBezier(0.4, 0., 1., 1.).at(self.ms / 240.);
        let layer = |body: El, opacity: f32, offset: f32, scale: f32| {
            el().absolute()
                .top(0.)
                .left(0.)
                .w_full()
                .h_full()
                .opacity(opacity)
                .transform(
                    scale,
                    PANE_WIDTH * 0.5 * (1. - scale),
                    318. * (1. - scale) + offset,
                )
                .child(body)
        };
        if let Some((_, page)) = &self.previous {
            let old = super::transition::filtered(
                &mut self.raster,
                page.still(),
                self.dpi,
                2. * exit,
                t.dark,
            );
            stack = stack.child(layer(old, 1. - exit, -34. * dir * exit, 1. - 0.045 * exit));
        }
        // Do not expose invisible controls to hit testing during the delay.
        if self.ms <= 110. {
            return stack;
        }
        let body = if self.ms < 240. {
            super::transition::filtered(&mut self.raster, view, self.dpi, 2. * (1. - enter), t.dark)
        } else {
            view
        };
        stack.child(layer(
            body,
            enter,
            44. * dir * (1. - enter),
            1. - 0.055 * (1. - enter),
        ))
    }
}
