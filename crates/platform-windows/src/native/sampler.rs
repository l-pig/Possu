use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sampler {
    Editor,
    Standalone,
}

impl Editor {
    pub(super) fn sampler_bar(&self) -> bool {
        self.sampler == Some(Sampler::Editor) && bars(self).0.contains(self.state.cursor)
    }

    pub(super) fn confirm_sample(&mut self, copy: bool) -> Option<Action> {
        if self.sampler == Some(Sampler::Standalone) {
            return Some(Action::Color);
        }
        if copy {
            return Some(Action::CopySample);
        }
        let color = self.source.sample(self.state.sample_point())?;
        self.sampler = None;
        self.state.apply_sample(color);
        None
    }

    pub(super) fn sample_key(&mut self, k: KeyCode, shift: bool) -> Option<Action> {
        let step = if shift { 10 } else { 1 };
        let mut p = self.state.sample_point();
        match k {
            KeyCode::ArrowLeft => p.x -= step,
            KeyCode::ArrowRight => p.x += step,
            KeyCode::ArrowUp => p.y -= step,
            KeyCode::ArrowDown => p.y += step,
            KeyCode::Enter | KeyCode::Space => return self.confirm_sample(shift),
            KeyCode::KeyC => return Some(Action::Color),
            KeyCode::Escape if self.sampler == Some(Sampler::Standalone) => {
                return Some(Action::Cancel);
            }
            KeyCode::Escape | KeyCode::KeyI => {
                if self.sampler == Some(Sampler::Editor) {
                    self.sampler = None;
                }
                return None;
            }
            _ => return None,
        }
        self.motion(p);
        self.warp = Some(self.state.sample_point());
        None
    }
}
