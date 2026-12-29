//! A live text draft occupies its original layer. Only final submission writes history.
use super::*;
pub(super) use possu_capture::text::TextEdit;
use possu_capture::text::{Key, LIMIT};
use windows_sys::Win32::UI::Input::Ime::*;
impl Editor {
    pub(super) fn begin_text(&mut self, index: Option<usize>, at: Option<i32>) {
        let offset = index.zip(at).map(|(i, x)| {
            draw::text_metrics(self.frame.dc, &self.state.history.marks[i]).nearest(x)
        });
        self.state.start_text(index, offset);
    }
    pub(super) fn text_key(&mut self, k: u16) {
        match k {
            VK_ESCAPE => self.state.finish_text(false),
            VK_RETURN => self.state.finish_text(true),
            _ => {
                if let Some(session) = &mut self.state.text {
                    let text = &mut self.state.history.marks[session.index].text;
                    if down(VK_CONTROL) {
                        match k {
                            VK_A => session.key(text, Key::SelectAll, false),
                            VK_C | VK_X if !session.range().is_empty() => {
                                if crate::clipboard::copy(&text[session.range()]).is_ok()
                                    && k == VK_X
                                {
                                    session.replace(text, "");
                                }
                            }
                            VK_V => {
                                if let Some(s) = surface::clipboard_text(LIMIT) {
                                    session.paste(text, &s);
                                }
                            }
                            _ => {}
                        }
                        return;
                    }
                    let key = match k {
                        VK_HOME => Key::Home,
                        VK_END => Key::End,
                        VK_LEFT => Key::Left,
                        VK_RIGHT => Key::Right,
                        VK_DELETE => Key::Delete,
                        VK_BACK => Key::Backspace,
                        _ => return,
                    };
                    session.key(text, key, down(VK_SHIFT));
                }
            }
        }
    }
    pub(super) fn text_pointer(&mut self, x: i32, extend: bool, word: bool) {
        let session = self.state.text.as_mut().unwrap();
        let m = &self.state.history.marks[session.index];
        let at = draw::text_metrics(self.frame.dc, m).nearest(x);
        session.pointer(&m.text, at, extend, word);
    }
    pub(super) unsafe fn position_ime(&self, hwnd: HWND) {
        if let Some(edit) = &self.state.text
            && self.state.edit.is_none()
        {
            let m = &self.state.history.marks[edit.index];
            let metrics = draw::text_metrics(self.frame.dc, m);
            let x = metrics.x(edit.caret);
            let imc = ImmGetContext(hwnd);
            if !imc.is_null() {
                ImmSetCompositionWindow(
                    imc,
                    &COMPOSITIONFORM {
                        dwStyle: CFS_POINT,
                        ptCurrentPos: POINT { x, y: m.start.y },
                        ..Default::default()
                    },
                );
                ImmSetCandidateWindow(
                    imc,
                    &CANDIDATEFORM {
                        dwStyle: CFS_CANDIDATEPOS,
                        ptCurrentPos: POINT {
                            x,
                            y: metrics.bounds.b,
                        },
                        ..Default::default()
                    },
                );
                ImmReleaseContext(hwnd, imc);
            }
        }
    }
}
