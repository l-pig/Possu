use super::*;
use possu_capture::{measure::Measurement, raster};

pub(super) use possu_capture::measure::Ruler;
impl Editor {
    pub(super) fn measuring(&self) -> bool {
        self.ruler.as_ref().is_some_and(|r| r.dragging)
    }
    pub(super) fn ruler_bar(&self) -> bool {
        self.state.chosen && !self.measuring() && bars(self).0.contains(self.state.cursor)
    }
    // Keep the readout fixed after release so that it can be clicked.
    pub(super) fn readout_box(&self, m: Measurement) -> Area {
        m.readout_box(
            self.monitor_at(m.end),
            bars(self).0,
            self.state.chosen,
            |n| self.state.px(n),
        )
    }
    pub(super) fn on_readout(&self) -> bool {
        !self.measuring()
            && self
                .ruler
                .as_ref()
                .and_then(|r| r.measurement)
                .is_some_and(|m| self.readout_box(m).contains(self.state.cursor))
    }
    pub(super) fn ruler_move(&mut self, snap: bool) {
        if let Some(r) = &mut self.ruler
            && r.dragging
            && let Some(m) = &mut r.measurement
        {
            m.adjust(self.state.sample_point(), self.state.bounds, snap);
        }
    }
    pub(super) fn ruler_press(&mut self, double: bool) -> Option<Action> {
        if !double && self.on_readout() {
            return Some(Action::CopyDistance);
        }
        self.ruler = Some(Ruler {
            measurement: Some(Measurement::new(self.state.sample_point())),
            dragging: true,
            copied: false,
        });
        None
    }
    pub(super) fn ruler_key(&mut self, k: KeyCode, ctrl: bool, shift: bool) -> Option<Action> {
        if k == KeyCode::Escape || (self.state.chosen && k == KeyCode::KeyD) {
            if !self.state.chosen {
                return Some(Action::Cancel);
            }
            self.ruler = None;
            return None;
        }
        if k == KeyCode::KeyR {
            self.ruler = Some(Ruler::default());
            return None;
        }
        if self.state.chosen && !self.measuring() {
            match k {
                KeyCode::Enter => return Some(Action::Copy),
                KeyCode::F3 => return Some(Action::Pin),
                KeyCode::KeyS if ctrl => return Some(Action::Save),
                _ => {}
            }
        }
        let r = self.ruler.as_mut()?;
        let m = r.measurement.as_mut()?;
        if k == KeyCode::KeyC && ctrl {
            return Some(Action::CopyDistance);
        }
        let step = if shift { 10 } else { 1 };
        let mut p = m.end;
        match k {
            KeyCode::ArrowLeft => p.x -= step,
            KeyCode::ArrowRight => p.x += step,
            KeyCode::ArrowUp => p.y -= step,
            KeyCode::ArrowDown => p.y += step,
            _ => return None,
        }
        m.adjust(p, self.state.bounds, false);
        r.copied = false;
        None
    }
    pub(super) fn draw_measurement(&mut self) {
        let Some(r) = &self.ruler else {
            return;
        };
        let dpi = self.state.dpi;
        let d = |x: i32| (x * dpi + 48) / 96;
        let (a, text) = if let Some(m) = r.measurement {
            raster::ruler(&mut self.frame, self.state.bounds, m, dpi);
            let (w, h, l) = m.dimensions();
            (
                self.readout_box(m),
                format!("W {w}  |  H {h}  |  L {l:.1} px"),
            )
        } else {
            let s = self.cursor_monitor();
            (
                area(s.l + (s.w() - d(324)) / 2, s.t + d(24), d(324), d(28)),
                "拖动测距 · Shift 锁定方向 · Ctrl+C 复制 · Esc 退出".into(),
            )
        };
        raster::translucent_panel(&mut self.frame, a, d(6), 0x1e293b, 235);
        draw::label(&mut self.frame, a, &text, d(12), 0xffffff);
        if r.copied {
            let s = self.cursor_monitor();
            let toast = area(s.l + (s.w() - d(120)) / 2, s.t + d(24), d(120), d(28));
            raster::translucent_panel(&mut self.frame, toast, d(6), 0x1e293b, 235);
            draw::label(&mut self.frame, toast, "已复制测距读数", d(12), 0xffffff);
        }
    }
}
