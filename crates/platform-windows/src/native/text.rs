//! A live text draft occupies its original layer. Only final submission writes history.
use super::*;
pub(super) use possu_capture::text::TextEdit;
use possu_capture::text::{Key, LIMIT};

impl Editor {
    pub(super) fn begin_text(&mut self, index: Option<usize>, at: Option<i32>) {
        let offset = index
            .zip(at)
            .map(|(i, x)| draw::text_metrics(&self.state.history.marks[i]).nearest(x));
        self.state.start_text(index, offset);
    }
    pub(super) fn text_key(&mut self, k: KeyCode) {
        match k {
            KeyCode::Escape => self.state.finish_text(false),
            KeyCode::Enter => self.state.finish_text(true),
            _ => {
                if let Some(session) = &mut self.state.text {
                    let text = &mut self.state.history.marks[session.index].text;
                    if self.ctrl {
                        match k {
                            KeyCode::KeyA => session.key(text, Key::SelectAll, false),
                            KeyCode::KeyC | KeyCode::KeyX if !session.range().is_empty() => {
                                if crate::clipboard::copy(&text[session.range()]).is_ok()
                                    && k == KeyCode::KeyX
                                {
                                    session.replace(text, "");
                                }
                            }
                            KeyCode::KeyV => {
                                if let Some(s) = surface::clipboard_text(LIMIT) {
                                    session.paste(text, &s);
                                }
                            }
                            _ => {}
                        }
                        return;
                    }
                    let key = match k {
                        KeyCode::Home => Key::Home,
                        KeyCode::End => Key::End,
                        KeyCode::ArrowLeft => Key::Left,
                        KeyCode::ArrowRight => Key::Right,
                        KeyCode::Delete => Key::Delete,
                        KeyCode::Backspace => Key::Backspace,
                        _ => return,
                    };
                    session.key(text, key, self.input.shift);
                }
            }
        }
    }
    pub(super) fn text_pointer(&mut self, x: i32, extend: bool, word: bool) {
        let session = self.state.text.as_mut().unwrap();
        let m = &self.state.history.marks[session.index];
        let at = draw::text_metrics(m).nearest(x);
        session.pointer(&m.text, at, extend, word);
    }
    pub(super) fn ime_area(&self) -> Option<Area> {
        let edit = self.state.text.as_ref()?;
        if self.state.edit.is_some() {
            return None;
        }
        let m = &self.state.history.marks[edit.index];
        let metrics = draw::text_metrics(m);
        Some(area(
            metrics.x(edit.caret),
            m.start.y,
            1,
            metrics.bounds.h(),
        ))
    }
}
