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
        // Selection and erasure have no ink of their own. Keep the new color
        // in the shared drawing palette without changing privacy masks.
        if self.state.options_tool() == Some(Tool::Mosaic)
            || self
                .state
                .selected
                .is_some_and(|i| self.state.history.marks[i].tool == Tool::Mosaic)
        {
            self.state.color = color;
        } else {
            self.state.apply_property(false, color);
        }
        None
    }

    pub(super) fn sample_key(&mut self, k: u16, shift: bool) -> Option<Action> {
        let step = if shift { 10 } else { 1 };
        let mut p = self.state.sample_point();
        match k {
            VK_LEFT => p.x -= step,
            VK_RIGHT => p.x += step,
            VK_UP => p.y -= step,
            VK_DOWN => p.y += step,
            VK_RETURN | VK_SPACE => return self.confirm_sample(shift),
            VK_C => return Some(Action::Color),
            VK_ESCAPE if self.sampler == Some(Sampler::Standalone) => return Some(Action::Cancel),
            VK_ESCAPE | VK_I => {
                if self.sampler == Some(Sampler::Editor) {
                    self.sampler = None;
                }
                return None;
            }
            _ => return None,
        }
        self.motion(p);
        #[cfg(not(test))]
        unsafe {
            let pos = screen_point(self.state.sample_point(), self.origin);
            SetCursorPos(pos.x, pos.y);
        }
        None
    }
}
