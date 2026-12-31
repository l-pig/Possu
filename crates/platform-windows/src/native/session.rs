use super::*;
use possu_capture::overlay::{self, Button, Client, Input, ModifiersState};
use std::time::{Duration, Instant};

pub(super) struct Session<'a> {
    editor: &'a mut Editor,
    channel: Option<crate::pins::Session>,
    shortcut: crate::pin_shortcut::Shortcut,
    mods: ModifiersState,
    deadline: Option<Instant>,
    outcome: Option<Action>,
    pub(super) pinned: Option<Surface>,
    layer: Option<Layer>,
    step_bounds: Option<Area>,
    preview: Option<possu_capture::brush::Preview>,
    mosaic: Option<(Surface, possu_capture::mosaic::Preview)>,
    dirty: bool,
    preedit: Option<(String, Option<usize>)>,
}
impl<'a> Session<'a> {
    pub(super) fn new(editor: &'a mut Editor) -> Self {
        Self {
            editor,
            channel: None,
            shortcut: crate::pin_shortcut::Shortcut::load(),
            mods: ModifiersState::empty(),
            deadline: None,
            outcome: None,
            pinned: None,
            layer: None,
            step_bounds: None,
            preview: None,
            mosaic: None,
            dirty: true,
            preedit: None,
        }
    }
    fn redraw_mosaic(&mut self) -> Option<Area> {
        let e = &mut self.editor;
        let first = self.mosaic.is_none();
        if first {
            // Reuse the committed crop, isolated from the border and other editor chrome.
            let pending = e.state.pending.take();
            e.render_scene(true, Some(&mut self.layer));
            e.state.pending = pending;
            self.mosaic = self.layer.take().map(|l| (l.image, Default::default()));
        }
        let Some((crop, preview)) = &mut self.mosaic else {
            e.render(true);
            return None;
        };
        let sel = e.state.sel;
        let local =
            preview.append_crop(crop, pt(sel.l, sel.t), e.state.pending.as_ref().unwrap())?;
        let damage = area(sel.l + local.l, sel.t + local.t, local.w(), local.h());
        if draw::overlaps_badge(e, damage) || !e.frame.copy(crop, local, damage.l, damage.t) {
            e.render(true);
        } else {
            draw::repair_border(e, damage);
            draw::mosaic_ring(e);
        }
        (!first).then_some(damage)
    }
    fn redraw_step(&mut self) -> Option<Area> {
        let e = &mut self.editor;
        let clip = e.state.sel;
        let m = e.state.pending.as_ref().unwrap();
        let current = m.step_damage(clip);
        let previous = self.step_bounds.replace(current);
        let Some(old) = previous else {
            // The first frame also removes the toolbar and magnifier.
            e.render_scene(true, Some(&mut self.layer));
            return None;
        };
        let damage = Area {
            l: old.l.min(current.l),
            t: old.t.min(current.t),
            r: old.r.max(current.r),
            b: old.b.max(current.b),
        };
        if let Some(layer) = &mut self.layer
            && layer.crop == clip
            && layer.count == e.state.history.marks.len()
            && !draw::overlaps_badge(e, damage)
            && e.frame.copy(
                &mut layer.image,
                area(old.l - clip.l, old.t - clip.t, old.w(), old.h()),
                old.l,
                old.t,
            )
        {
            draw::step(&mut e.frame, clip, m, layer.steps + 1, false);
            draw::repair_border(e, damage);
        } else {
            e.render_scene(true, Some(&mut self.layer));
        }
        Some(damage)
    }
    fn render(&mut self) {
        let e = &mut self.editor;
        // Composition is transient. Never put it in undo history or exported pixels.
        if let Some((value, at)) = &self.preedit
            && let Some(edit) = &mut e.state.text
        {
            let i = edit.index;
            let text = &mut e.state.history.marks[i].text;
            let old = text.clone();
            let range = edit.range();
            let start = range.start;
            text.replace_range(range, value);

            let mut preview =
                text::TextEdit::new(i, None, start + at.unwrap_or(value.len()).min(value.len()));
            std::mem::swap(edit, &mut preview);
            e.render(true);
            e.state.text = Some(preview);
            e.state.history.marks[i].text = old;
        } else {
            let editing_step = e
                .state
                .selected
                .is_some_and(|i| e.state.history.marks[i].tool == Tool::Number);
            let stable = e.state.chosen
                && !e.state.typing()
                && e.state.edit.is_none()
                && e.sampler.is_none()
                && e.ruler.is_none()
                && ((editing_step
                    && matches!(e.state.drag, None | Some(Drag::Mark(..) | Drag::Anchor(..))))
                    || (e.state.selected.is_none()
                        && (!e.state.history.marks.is_empty()
                            || e.state.tool == Some(Tool::Number))
                        && matches!(e.state.drag, None | Some(Drag::Draw))
                        && e.state.pending.as_ref().is_none_or(|m| {
                            matches!(m.tool, Tool::Rect | Tool::Oval | Tool::Arrow | Tool::Mosaic)
                        })));
            if stable {
                e.render_scene(true, Some(&mut self.layer));
            } else {
                self.layer = None;
                e.render(true);
            }
        }
    }
}
impl Client for Session<'_> {
    fn opened(&mut self, _window: &std::sync::Arc<overlay::Window>) {
        self.channel = crate::pins::Session::new(String::new());
    }
    fn handoff(&self) -> bool {
        matches!(self.outcome, Some(Action::Scroll | Action::Record))
    }
    fn minimum_handoff_age(&self) -> Duration {
        // Turning a just-opened editor into a layered border can leave a
        // fading desktop snapshot in the first frames of a recording.
        if matches!(self.outcome, Some(Action::Record)) {
            Duration::from_millis(500)
        } else {
            Duration::ZERO
        }
    }
    fn needs_redraw(&self) -> bool {
        self.dirty
    }
    fn redraw(&mut self) -> Option<Area> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        if self.editor.results.is_some() {
            self.render();
            if let Some(mut results) = self.editor.results.take() {
                results.draw(self.editor);
                self.editor.results = Some(results);
            }
            return None;
        }
        if let Some(draw::StepHover::Visible(a, background)) =
            self.layer.as_mut().and_then(|l| l.hover.as_mut())
        {
            self.editor
                .frame
                .copy(background, area(0, 0, a.w(), a.h()), a.l, a.t);
            draw::loupe_contents(self.editor, *a);
            return Some(*a);
        }
        if matches!(self.editor.state.drag, Some(Drag::Draw))
            && self
                .editor
                .state
                .pending
                .as_ref()
                .is_some_and(|m| m.tool == Tool::Number)
            && self.editor.copied.is_none()
        {
            return self.redraw_step();
        }
        if self
            .editor
            .state
            .pending
            .as_ref()
            .is_some_and(|m| m.mosaic_brush)
            && self.editor.copied.is_none()
        {
            return self.redraw_mosaic();
        }
        self.step_bounds = None;
        let e = &mut self.editor;
        if matches!(e.state.drag, Some(Drag::Draw))
            && e.state.pending.as_ref().is_some_and(|m| m.tool.brush())
            && e.copied.is_none()
        {
            let first = self.preview.is_none();
            if first {
                // Hide the toolbar once. The desktop and committed history then
                // stay in the framebuffer for the lifetime of this stroke.
                let pending = e.state.pending.take();
                // Reuse the last hover background, then free it while drawing.
                if self.layer.is_some() {
                    e.render_scene(true, Some(&mut self.layer));
                    self.layer = None;
                } else {
                    e.render(true);
                }
                e.state.pending = pending;
            }
            let clip = e.state.sel;
            let preview = self.preview.get_or_insert_default();
            let damage = preview.append(&mut e.frame, clip, e.state.pending.as_ref().unwrap());
            if let Some(a) = damage {
                // A translucent size badge can overlap a crop against the
                // top of the screen. Rebuild its true background in that case.
                if draw::overlaps_badge(e, a) {
                    e.render(true);
                } else {
                    draw::repair_border(e, a);
                }
            }
            return if first { None } else { damage };
        }
        self.preview = None;
        self.render();
        None
    }
    fn frame(&self) -> &[u32] {
        self.editor.frame.rgb()
    }
    fn cursor(&self) -> (usize, &'static [u8]) {
        cursor::asset(self.editor)
    }
    fn ime(&self) -> Option<Area> {
        self.editor.ime_area()
    }
    fn warp(&mut self) -> Option<Point> {
        self.editor.warp.take()
    }
    fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
    fn focus(&self, focused: bool) {
        if let Some(c) = &self.channel {
            c.set("focused", focused);
        }
    }
    fn activation_pending(&self) -> bool {
        self.editor
            .instance
            .as_ref()
            .is_some_and(|instance| instance.activations().next().is_some())
    }
    fn shortcut_pending(&self) -> bool {
        self.channel
            .as_ref()
            .is_some_and(|c| c.pending() && c.take("enable"))
    }
    fn input(&mut self, input: Input) -> bool {
        let e = &mut self.editor;
        use ocr::Status;
        if ocr::results::handle(e, &input) {
            if matches!(
                input,
                Input::Pointer(Button::Down | Button::Double, ..) | Input::Key(..)
            ) {
                match e.ocr {
                    Status::CopiedAll => {
                        self.deadline = Some(Instant::now() + Duration::from_millis(1200))
                    }
                    Status::Notice(_) => {
                        self.deadline = Some(Instant::now() + Duration::from_secs(2))
                    }
                    _ => {}
                }
            }
            self.dirty = true;
            self.layer = None;
            return true;
        }
        match &e.ocr {
            Status::Working(job) if !matches!(input, Input::Modifiers(_)) => {
                match input {
                    Input::Key(KeyCode::Escape, false) => {
                        // Only this event loop owns clipboard writes. Dropping the
                        // handle also discards a result racing with cancellation.
                        e.ocr = Status::Idle;
                        self.deadline = None;
                    }
                    Input::Timeout if job.is_finished() => {
                        let Status::Working(job) = std::mem::replace(&mut e.ocr, Status::Idle)
                        else {
                            unreachable!()
                        };
                        e.ocr = Status::publish(
                            e,
                            job.join().unwrap_or(Err(ocr::FAILED)),
                            crate::clipboard::copy,
                        );
                        let ms = if matches!(e.ocr, Status::Copied(_)) {
                            3500
                        } else {
                            2000
                        };
                        self.deadline = Some(Instant::now() + Duration::from_millis(ms));
                    }
                    Input::Timeout => {
                        self.deadline = Some(Instant::now() + Duration::from_millis(40));
                        return true;
                    }
                    _ => return true,
                }
                self.dirty = true;
                self.layer = None;
                return true;
            }
            // Clear feedback and dispatch the same event to the editor.
            Status::CopiedAll | Status::Copied(_) | Status::Notice(_)
                if matches!(
                    input,
                    Input::Timeout
                        | Input::Key(..)
                        | Input::Shortcut
                        | Input::Wheel(_)
                        | Input::Pointer(Button::Down | Button::Double | Button::Right, ..)
                ) =>
            {
                e.ocr = Status::Idle;
                self.deadline = None;
            }
            _ => {}
        }
        let mut action = None;
        let motion = matches!(input, Input::Pointer(Button::Move, ..));
        let press = matches!(input, Input::Pointer(Button::Down, ..));
        let commit_step = matches!(input, Input::Pointer(Button::Up, ..))
            && matches!(e.state.drag, Some(Drag::Draw))
            && e.state
                .pending
                .as_ref()
                .is_some_and(|m| m.tool == Tool::Number);
        match input {
            Input::Timeout => {
                self.deadline = None;
                e.copied = None;
                if let Some(r) = &mut e.ruler {
                    r.copied = false;
                }
            }
            Input::Pointer(Button::Right, p, _, _) => {
                self.preedit = None;
                if e.ruler.is_some() && e.state.chosen {
                    e.ruler = None;
                } else if e.sampler == Some(Sampler::Editor) {
                    e.motion(p);
                    action = Some(Action::CopySample);
                } else if e.state.edit.is_some() {
                    e.state.end_edit(false);
                } else if e.state.typing() {
                    e.state.finish_text(false);
                } else {
                    return false;
                }
            }
            Input::Pointer(Button::Cancel, ..) => {
                self.preedit = None;
                self.mods = ModifiersState::empty();
                e.input.shift = false;
                e.ctrl = false;
                e.release();
            }
            Input::Wheel(dir) => {
                if e.ruler.is_none() && e.sampler.is_none() && e.over_width_control() {
                    e.state.step_width(dir);
                }
            }
            Input::Pointer(event, p, pressure, time_ms) => {
                if event != Button::Move {
                    self.preedit = None;
                }
                e.input = possu_capture::brush::Input {
                    time_ms,
                    pressure,
                    shift: self.mods.shift_key(),
                };
                // Keep the live sampler in sync with the pixel copied by C.
                let idle = e.state.cursor == p;
                e.motion(p);
                match event {
                    Button::Double
                        if e.ruler.is_none()
                            && e.sampler.is_none()
                            && e.state.edit.is_none()
                            && e.state.chosen
                            && e.state.sel.contains(p)
                            && e.state.tool.is_none()
                            && !bars(e).0.contains(p)
                            && (e.state.options_tool().is_none() || !bars(e).1.contains(p))
                            && e.state.selected.is_none()
                            && e.mark_at(p).is_none() =>
                    {
                        action = Some(Action::Copy)
                    }
                    Button::Down | Button::Double => {
                        action = if event == Button::Double {
                            e.mouse_down(true)
                        } else {
                            e.press()
                        };
                    }
                    Button::Up => {
                        if e.measuring()
                            && !e.state.chosen
                            && e.ruler
                                .as_ref()
                                .and_then(|r| r.measurement)
                                .is_some_and(|m| m.start != m.end)
                        {
                            action = Some(Action::CopyDistance);
                        }
                        e.release();
                    }
                    _ if idle => return true,
                    _ => {}
                }
            }

            Input::Modifiers(m) => {
                self.mods = m;
                e.ctrl = m.control_key();
                e.input.shift = m.shift_key();
                if e.measuring() {
                    e.ruler_move(e.input.shift);
                }
            }
            Input::Text(value) => {
                self.preedit = None;
                if e.state.edit.is_none()
                    && let Some(edit) = &mut e.state.text
                {
                    let value: String = value.chars().filter(|c| !c.is_control()).collect();
                    if !value.is_empty() {
                        edit.replace(&mut e.state.history.marks[edit.index].text, &value);
                    }
                }
            }
            Input::Preedit(value, at) => {
                self.preedit = (!value.is_empty()
                    && value.len() <= possu_capture::text::LIMIT
                    && e.ime_area().is_some())
                .then_some((value, at));
            }
            Input::Key(..) | Input::Shortcut => {
                let toggle_pointer = matches!(input, Input::Shortcut)
                    || matches!(input, Input::Key(key, _) if self.shortcut.matches(key, self.mods));
                if toggle_pointer
                    && e.sampler.is_none()
                    && e.ruler.is_none()
                    && !e.state.typing()
                    && e.state.edit.is_none()
                {
                    if !matches!(input, Input::Key(_, true)) && e.state.drag.is_none() {
                        e.show_pointer = !e.show_pointer;
                    }
                } else if let Input::Key(key, repeat) = input
                    && !(repeat && key == KeyCode::KeyM)
                    && !self.mods.alt_key()
                    && !self.mods.super_key()
                {
                    action = e.key(key);
                }
            }
        }
        match action {
            Some(Action::Undo) => {
                e.state.finish();
                e.state.selected = None;
                e.state.history.undo();
            }
            Some(Action::Redo) => {
                e.state.finish();
                e.state.selected = None;
                e.state.history.redo();
            }
            Some(op @ (Action::Scroll | Action::Record | Action::Cancel)) => {
                e.results = None;
                e.state.finish();
                self.outcome = Some(op);
                return false;
            }
            Some(Action::CopyDistance) => {
                if let Some(r) = &mut e.ruler
                    && let Some(m) = r.measurement
                {
                    if crate::clipboard::copy(&m.readout()).is_ok() {
                        r.copied = true;
                        self.deadline = Some(Instant::now() + Duration::from_millis(1200));
                    } else {
                        alert("无法复制测距读数");
                    }
                }
            }
            Some(Action::CopySample) => {
                if let Some(color) = e.source.sample(e.state.sample_point())
                    && surface::copy_rgb(color)
                {
                    e.sampler = None;
                    e.copied = Some(color);
                    self.deadline = Some(Instant::now() + Duration::from_millis(1200));
                } else {
                    alert("无法复制色值");
                }
            }
            Some(Action::Color) => {
                if e.source
                    .sample(e.state.sample_point())
                    .is_some_and(surface::copy_rgb)
                {
                    return false;
                } else {
                    alert("无法复制色值")
                }
            }
            Some(Action::Ocr) => {
                e.results = None;
                e.copied = None;
                e.ocr = ocr::start(e);
                let ms = if matches!(e.ocr, Status::Working(_)) {
                    40
                } else {
                    2000
                };
                self.deadline = Some(Instant::now() + Duration::from_millis(ms));
            }
            Some(Action::Copy) => {
                e.state.finish();
                if !e.render(false) {
                    alert("无法生成截图，请缩小选区。")
                } else if e.frame.clipboard(e.state.sel) {
                    return false;
                } else {
                    alert("剪贴板不可用，请重试。")
                }
            }
            Some(op) => {
                if let Some(mut image) = e.output() {
                    match op {
                        Action::Pin => {
                            self.pinned = Some(image);
                            return false;
                        }
                        Action::Save => match image.save() {
                            Some(true) => return false,
                            None => {}
                            Some(false) => alert("无法保存 PNG，请检查路径和可用空间。"),
                        },
                        _ => {}
                    }
                } else {
                    alert("无法生成截图，请缩小选区。")
                }
            }
            None => {}
        }
        if e.results.as_ref().is_some_and(|results| results.stale(e)) {
            e.results = None;
            self.layer = None;
        }
        // Only motion over an unchanged selection and the start of a new
        // draft leave the committed background intact.
        if let Some(layer) = &mut self.layer
            && layer.hover.is_some()
        {
            if !motion || !draw::step_canvas(e) {
                layer.hover = None;
            } else if matches!(layer.hover, Some(draw::StepHover::Hidden)) {
                // Only the native cursor changes when there is no room for a loupe.
                return true;
            }
        }
        if !motion {
            self.step_bounds = None;
        }
        if !(motion || commit_step || press && matches!(e.state.drag, Some(Drag::Draw))) {
            self.layer = None;
        }
        // A release and the next press may arrive before the next redraw.
        if !matches!(e.state.drag, Some(Drag::Draw)) {
            self.preview = None;
            self.mosaic = None;
        }
        self.dirty = true;
        true
    }
}
pub(super) fn configure_loop(_builder: &mut overlay::EventLoopBuilder<()>) {
    #[cfg(test)]
    {
        use overlay::EventLoopBuilderExtWindows;
        _builder.with_any_thread(true);
    }
}
pub(super) unsafe fn edit(e: &mut Editor) -> Option<Surface> {
    loop {
        let bounds = area(e.origin.x, e.origin.y, e.frame.w, e.frame.h);
        let mouse = mouse_position(e.origin);
        e.motion(mouse);
        e.ctrl = false;
        e.input.shift = false;
        let mut session = Session::new(e);
        let owner = match overlay::run(&mut session, bounds, mouse, configure_loop) {
            Ok(owner) => owner,
            Err(err) => {
                alert(&format!("无法打开截图编辑器，{err}"));
                return None;
            }
        };
        let Some(owner) = owner else {
            return session.pinned;
        };
        let action = session.outcome;
        drop(session);
        match action {
            Some(Action::Scroll) => match scroll::run(&owner, e) {
                scroll::Exit::Back => {}
                scroll::Exit::Done => return None,
                scroll::Exit::Pin(image) => return Some(image),
            },
            Some(Action::Record) => match record::run(e, Some(owner)) {
                Ok(()) => return None,
                Err(err) => alert(&err),
            },
            _ => unreachable!("only scroll and record take over the editor"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_frames_match_full_frames() {
        for tool in [Tool::Pen, Tool::Highlighter, Tool::Mosaic] {
            let mut editor = super::super::tests::sample();
            editor.state.mosaic_brush = tool == Tool::Mosaic;
            editor.state.tool = Some(tool);
            let mut session = Session::new(&mut editor);
            let mut prior = session.frame().to_vec();
            for (i, p) in [
                pt(540, 520),
                pt(640, 520),
                pt(808, 440),
                pt(940, 560),
                pt(1140, 620),
                pt(900, 520),
                pt(450, 390),
                pt(450, 390),
            ]
            .into_iter()
            .enumerate()
            {
                let button = match i {
                    0 => Button::Down,
                    7 => Button::Up,
                    _ => Button::Move,
                };
                assert!(session.input(Input::Pointer(button, p, Some(0.65), i as u32 * 5)));
                let damage = session.redraw();
                if (1..7).contains(&i) {
                    assert!(damage.is_some());
                }
                if let Some(a) = damage {
                    for y in a.t..a.b {
                        let range = (y * 1280 + a.l) as usize..(y * 1280 + a.r) as usize;
                        prior[range.clone()].copy_from_slice(&session.frame()[range]);
                    }
                } else {
                    prior.copy_from_slice(session.frame());
                }
                session.editor.render(true);
                assert!(session.frame() == prior, "{tool:?} frame {i}");
            }
        }
    }
    fn check_step_frame(s: &mut Session<'_>, input: Input) -> Option<Area> {
        let mut shown = s.frame().to_vec();
        assert!(s.input(input));
        let dirty = s.needs_redraw();
        let damage = s.redraw();
        if let Some(a) = damage {
            for y in a.t..a.b {
                let row = (y * 1280 + a.l) as usize..(y * 1280 + a.r) as usize;
                shown[row.clone()].copy_from_slice(&s.frame()[row]);
            }
        } else if dirty {
            shown.copy_from_slice(s.frame());
        }
        assert!(s.editor.render(true));
        if let Some(i) = shown.iter().zip(s.frame()).position(|(a, b)| a != b) {
            panic!(
                "mismatch at {},{} cursor {:?}, damage {damage:?}",
                i % 1280,
                i / 1280,
                s.editor.state.cursor
            );
        }
        damage
    }

    #[test]
    fn step_preview_matches_full_render() {
        for (leader, arrow) in [
            (false, Arrow::Solid),
            (true, Arrow::Solid),
            (true, Arrow::Double),
            (true, Arrow::Curve),
            (true, Arrow::OpenCurve),
            (true, Arrow::Hollow),
        ] {
            let mut e = super::super::tests::sample();
            e.state.tool = Some(Tool::Number);
            e.state.step_mode(leader);
            e.state.arrow = arrow;
            for i in 0..8 {
                e.state
                    .history
                    .commit(Mark::new(Tool::Number, pt(340 + i * 40, 450), 0x0044dd, 4));
            }
            let mut s = Session::new(&mut e);
            let pointer = |b, x, y| Input::Pointer(b, pt(x, y), None, 0);
            check_step_frame(&mut s, pointer(Button::Move, 480, 520));
            assert!(check_step_frame(&mut s, pointer(Button::Move, 511, 490)).is_some());
            check_step_frame(&mut s, pointer(Button::Down, 560, 512));
            for p in [
                pt(800, 265),
                pt(560, 514),
                pt(420, 600),
                pt(1122, 746),
                pt(280, 226),
                pt(999, 700),
            ] {
                assert!(check_step_frame(&mut s, pointer(Button::Move, p.x, p.y)).is_some());
            }
            check_step_frame(&mut s, pointer(Button::Up, 999, 700));
            assert_eq!(s.layer.as_ref().unwrap().steps, 10);
            check_step_frame(&mut s, pointer(Button::Move, 550, 580));
            // Rapid second click, with no redraw between down and up.
            assert!(s.input(pointer(Button::Down, 620, 480)));
            check_step_frame(&mut s, pointer(Button::Up, 620, 480));
            assert_eq!(s.layer.as_ref().unwrap().steps, 11);
            check_step_frame(&mut s, Input::Modifiers(ModifiersState::CONTROL));
            check_step_frame(&mut s, Input::Key(KeyCode::KeyZ, false));
            assert_eq!(s.layer.as_ref().unwrap().steps, 10);
            check_step_frame(&mut s, Input::Key(KeyCode::KeyY, false));
            assert_eq!(s.layer.as_ref().unwrap().steps, 11);
        }
    }
    #[test]
    fn step_edit_preserves_later_layers() {
        let mut e = super::super::tests::sample();
        e.state.tool = None;
        let mut m = Mark::new(Tool::Number, pt(500, 505), 0xee8899, 4);
        m.end = pt(580, 530);
        e.state.history.commit(m);
        e.state
            .history
            .commit(Mark::new(Tool::Number, pt(603, 518), 0x113344, 4));
        let mut blur = Mark::new(Tool::Mosaic, pt(610, 490), 0, 6);
        blur.end = pt(730, 560);
        e.state.history.commit(blur);
        let mut s = Session::new(&mut e);
        for (b, x) in [
            (Button::Down, 500),
            (Button::Move, 520),
            (Button::Move, 620),
            (Button::Up, 620),
        ] {
            check_step_frame(&mut s, Input::Pointer(b, pt(x, 505), None, 0));
            assert_eq!(s.layer.as_ref().unwrap().count, 4);
        }
        let tip = s.editor.state.history.marks[4].end;
        for (b, p) in [
            (Button::Down, tip),
            (Button::Move, pt(740, 540)),
            (Button::Move, pt(760, 450)),
            (Button::Up, pt(760, 450)),
        ] {
            check_step_frame(&mut s, Input::Pointer(b, p, None, 0));
        }
        assert_eq!(s.editor.state.history.marks[4].end, pt(760, 450));
    }

    #[test]
    fn cached_shapes_and_hover_match_history_after_undo() {
        for tool in [Tool::Rect, Tool::Oval, Tool::Arrow, Tool::Mosaic] {
            let mut e = super::super::tests::sample();
            e.state.tool = Some(tool);
            let mut s = Session::new(&mut e);
            for (button, x) in [
                (Button::Move, 530),
                (Button::Down, 550),
                (Button::Move, 600),
                (Button::Move, 720),
                (Button::Up, 850),
                (Button::Move, 900),
            ] {
                assert!(s.input(Input::Pointer(button, pt(x, 300 + x / 4), None, 2)));
                s.redraw();
                let live = s.frame().to_vec();
                assert!(s.editor.render(true));
                assert!(live == s.frame(), "{tool:?} {button:?}");
            }
            assert!(s.input(Input::Modifiers(ModifiersState::CONTROL)));
            assert!(s.input(Input::Key(KeyCode::KeyZ, false)));
            s.redraw();
            let live = s.frame().to_vec();
            assert!(s.editor.render(true));
            assert!(live == s.frame());
            assert_eq!(s.editor.state.history.marks.len(), 4);
        }
    }

    #[test]
    #[ignore = "4K software rendering benchmark"]
    fn drawing_cost() {
        use std::hint::black_box;
        for (tool, leader) in [
            (Tool::Pen, false),
            (Tool::Highlighter, false),
            (Tool::Number, false),
            (Tool::Number, true),
        ] {
            let mut e =
                Editor::create(pt(0, 0), Surface::software(3840, 2160).unwrap(), vec![]).unwrap();
            e.state.chosen = true;
            e.state.sel = area(100, 100, 3620, 1920);
            e.state.tool = Some(tool);
            e.state.step_mode(leader);
            for n in 0..10 {
                let mut m = Mark::new(Tool::Pen, pt(300, 200 + n * 120), 0x9988cc, 4);
                for i in 1..201 {
                    m.brush_to(pt(300 + i * 10, 200 + n * 120 + i % 40), Default::default());
                }
                e.state.history.commit(m);
            }
            let mut session = Session::new(&mut e);
            session.input(Input::Pointer(Button::Down, pt(500, 700), Some(0.7), 0));
            session.redraw();
            let mut full = Duration::ZERO;
            let mut live = Duration::ZERO;
            let mut pixels = 0i64;
            for n in 1..=80 {
                for j in 0..4 {
                    let i = (n - 1) * 4 + j + 1;
                    session.input(Input::Pointer(
                        Button::Move,
                        pt(500 + i * 6, 700 + ((i as f32 * 0.04).sin() * 80.) as i32),
                        Some(0.7),
                        i as u32 * 2,
                    ));
                }
                let t = Instant::now();
                let rect = black_box(session.redraw()).unwrap();
                live += t.elapsed();
                pixels += (rect.w() * rect.h()) as i64;
                let t = Instant::now();
                black_box(session.editor.render(true));
                full += t.elapsed();
            }
            println!(
                "{tool:?} leader={leader} 4K 80 frames, 320 inputs, 10 prior strokes. Full {:?}/frame, incremental {:?}/frame, mean damage {} pixels",
                full / 80,
                live / 80,
                pixels / 80
            );
        }
    }
}
