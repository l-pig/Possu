//! Editing commands use UTF-8 grapheme boundaries. Only input events use UTF-16.
use crate::model::{Area, Mark};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Home,
    End,
    Left,
    Right,
    Backspace,
    Delete,
    SelectAll,
}
pub const LIMIT: usize = 4096;
pub struct TextEdit {
    pub index: usize,
    pub before: Option<Mark>,
    anchor: usize,
    pub caret: usize,
    surrogate: Option<u16>,
}
impl TextEdit {
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    fn place(&mut self, at: usize, extend: bool) {
        self.surrogate = None;
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
    }
    pub fn replace(&mut self, text: &mut String, value: &str) {
        let range = self.range();
        if text.len() - range.len() + value.len() > LIMIT {
            return;
        }
        let end = range.start + value.len();
        text.replace_range(range, value);
        // Combining characters may join a neighbouring grapheme after insertion.
        let boundary = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .find(|&i| i >= end)
            .unwrap_or(text.len());
        self.place(boundary, false);
    }
    fn move_by(&mut self, text: &str, key: Key, shift: bool) {
        let r = self.range();
        let pos = match key {
            Key::Home => 0,
            Key::End => text.len(),
            Key::Left if !shift && !r.is_empty() => r.start,
            Key::Right if !shift && !r.is_empty() => r.end,
            Key::Left => text[..self.caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i),
            _ => {
                self.caret
                    + text[self.caret..]
                        .graphemes(true)
                        .next()
                        .map_or(0, str::len)
            }
        };
        self.place(pos, shift);
    }

    pub fn new(index: usize, before: Option<Mark>, caret: usize) -> Self {
        Self {
            index,
            before,
            caret,
            anchor: caret,
            surrogate: None,
        }
    }
    pub fn key(&mut self, text: &mut String, k: Key, shift: bool) {
        match k {
            Key::SelectAll => {
                self.anchor = 0;
                self.place(text.len(), true);
            }
            Key::Left | Key::Right | Key::Home | Key::End => self.move_by(text, k, shift),
            Key::Backspace | Key::Delete => {
                if self.range().is_empty() {
                    self.move_by(
                        text,
                        if k == Key::Backspace {
                            Key::Left
                        } else {
                            Key::Right
                        },
                        true,
                    );
                }
                self.replace(text, "");
            }
        }
    }
    pub fn input(&mut self, text: &mut String, c: u16) {
        if c < 32 || c == 127 {
            return;
        }
        if (0xd800..=0xdbff).contains(&c) {
            self.surrogate = Some(c);
            return;
        }
        let pair = self.surrogate.take().into_iter().chain([c]);
        let value: String = char::decode_utf16(pair).flatten().collect();
        if !value.is_empty() {
            self.replace(text, &value);
        }
    }

    pub fn pointer(&mut self, text: &str, at: usize, extend: bool, word: bool) {
        self.place(at, extend);
        if word
            && let Some((start, s)) = text
                .split_word_bound_indices()
                .find(|(i, s)| i + s.len() > at.min(text.len().saturating_sub(1)))
        {
            self.anchor = start;
            self.caret = start + s.len();
        }
    }

    pub fn paste(&mut self, text: &mut String, input: &str) {
        let line = input
            .lines()
            .next()
            .unwrap_or("")
            .replace(['\r', '\t'], " ");
        if !line.is_empty() {
            self.replace(text, &line);
        }
    }
}
#[cfg(test)]
#[test]
fn keyboard_selection_and_single_grapheme_removal() {
    let mut s = String::from("A🇨🇳e\u{301}终");
    let mut edit = TextEdit {
        index: 0,
        before: None,
        anchor: 0,
        caret: 0,
        surrogate: None,
    };
    edit.key(&mut s, Key::Right, false);
    edit.key(&mut s, Key::Right, true);
    assert_eq!(&s[edit.range()], "🇨🇳");
    edit.replace(&mut s, "好");
    edit.key(&mut s, Key::Delete, false);
    assert_eq!(s, "A好终");
    edit.key(&mut s, Key::SelectAll, false);
    edit.replace(&mut s, "替换");
    assert_eq!(s, "替换");
}

pub struct Metrics {
    pub bounds: Area,
    // UTF-8 grapheme boundaries mapped to the advance of the UTF-16 prefix.
    stops: Vec<(usize, i32)>,
}
impl Metrics {
    pub fn nearest(&self, x: i32) -> usize {
        self.stops
            .iter()
            .min_by_key(|(_, at)| x.abs_diff(*at))
            .unwrap()
            .0
    }
    pub fn x(&self, offset: usize) -> i32 {
        self.stops
            .iter()
            .find(|(i, _)| *i == offset)
            .map_or(self.bounds.r, |v| v.1)
    }
}

impl Metrics {
    pub fn new(bounds: Area, text: &str, advances: &[i32]) -> Self {
        let mut stops = vec![(0, bounds.l)];
        let mut count = 0;
        for (i, g) in text.grapheme_indices(true) {
            count += g.encode_utf16().count();
            let Some(&x) = advances.get(count - 1) else {
                break;
            };
            stops.push((i + g.len(), bounds.l + x));
        }
        Self { bounds, stops }
    }
}
#[test]
fn surrogate_and_combining_selection() {
    let mut s = String::new();
    let mut e = TextEdit::new(0, None, 0);
    for c in "🍎e\u{301}".encode_utf16() {
        e.input(&mut s, c);
    }
    let m = Metrics::new(
        Area {
            l: 10,
            t: 0,
            r: 30,
            b: 15,
        },
        &s,
        &[0, 12, 18, 20],
    );
    assert_eq!(m.nearest(22), 4);
    assert_eq!(m.x(s.len()), 30);
    e.pointer(&s, 4, false, false);
    e.key(&mut s, Key::Delete, false);
    assert_eq!(s, "🍎");
    e.paste(&mut s, "甲\t乙\n丙");
    assert_eq!(s, "🍎甲 乙");
}
