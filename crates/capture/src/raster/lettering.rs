//! Measure and render from the same bundled face and the same glyph positions.
use super::*;
use crate::{
    properties::area,
    text::{Metrics, TextEdit},
};
use possu_core::brand::CAPTURE_FOCUS;

fn layout(m: &Mark, mut glyph: impl FnMut(usize, ttf_parser::GlyphId, f32, f32)) -> Metrics {
    let face = caption_face(true);
    let size = ((m.width * m.dpi + 48) / 96).max(1);
    let scale = size as f32 / face.units_per_em() as f32;
    let mut advances = Vec::with_capacity(m.text.len());
    let mut x = 0.;
    for (index, ch) in m.text.char_indices() {
        let id = face.glyph_index(ch).unwrap_or(ttf_parser::GlyphId(0));
        glyph(index, id, m.start.x as f32 + x, scale);
        x += face.glyph_hor_advance(id).unwrap_or_default() as f32 * scale;
        advances.extend(std::iter::repeat_n(x.round() as i32, ch.len_utf16()));
    }
    Metrics::new(
        area(
            m.start.x,
            m.start.y,
            (x.round() as i32).max(1),
            size * 6 / 5,
        ),
        &m.text,
        &advances,
    )
}
pub fn text_metrics(m: &Mark) -> Metrics {
    layout(m, |_, _, _, _| {})
}
pub fn paint_text(frame: &mut impl Canvas, clip: Area, m: &Mark, edit: Option<&TextEdit>) {
    let face = caption_face(true);
    let range = edit.map_or(0..0, TextEdit::range);
    let mut caret = None;
    if edit.is_some() {
        let metrics = text_metrics(m);
        let a = metrics.bounds;
        let x = metrics.x(range.start);
        if range.is_empty() {
            let width = (m.dpi / 48).max(1);
            let inset = (m.dpi / 96).min((a.h() - 1) / 2);
            caret = Some(area(
                x + if range.start == m.text.len() {
                    width
                } else {
                    0
                },
                a.t + inset,
                width,
                a.h() - 2 * inset,
            ));
        } else {
            highlight(frame, clip, area(x, a.t, metrics.x(range.end) - x, a.h()));
        }
    }
    let mut path = Outline::default();
    layout(m, |index, id, x, scale| {
        let em = scale * face.units_per_em() as f32;
        if x > clip.r as f32 + em || x + 2. * em < clip.l as f32 {
            return;
        }
        path.0.clear();
        if face.outline_glyph(id, &mut path).is_none() {
            return;
        }
        let transform =
            zeno::Transform::scale(scale, -scale).then_translate(x, m.start.y as f32 + em * 0.88);
        for cmd in &mut path.0 {
            *cmd = cmd.transform(&transform);
        }
        paint(
            frame,
            clip,
            &path.0,
            if range.contains(&index) {
                0xffffff
            } else {
                m.color
            },
            0.,
        );
    });
    if let Some(a) = caret {
        highlight(frame, clip, a);
    }
}
fn highlight(frame: &mut impl Canvas, clip: Area, mut a: Area) {
    a.l = a.l.max(clip.l);
    a.t = a.t.max(clip.t);
    a.r = a.r.min(clip.r);
    a.b = a.b.min(clip.b);
    shape(frame, a, 0, CAPTURE_FOCUS, 1, Some(CAPTURE_FOCUS));
}

/// A display row refers to the original string so soft wraps never enter copied text.
pub struct CaptionRow {
    pub bytes: std::ops::Range<usize>,
    pub metrics: Metrics,
}

pub fn wrap_caption(text: &str, size: i32, width: i32) -> Vec<CaptionRow> {
    use unicode_segmentation::UnicodeSegmentation;
    let face = caption_face(false);
    let scale = size as f32 / face.units_per_em() as f32;
    let mut rows = Vec::new();
    let mut advances = Vec::new();
    let mut start = 0;
    let mut x = 0.;
    let mut emit = |bytes: std::ops::Range<usize>, advances: &mut Vec<i32>| {
        let bounds = area(0, 0, advances.last().copied().unwrap_or(0), size);
        rows.push(CaptionRow {
            metrics: Metrics::new(bounds, &text[bytes.clone()], advances),
            bytes,
        });
        advances.clear();
    };
    let measure = |s: &str| {
        s.chars()
            .filter_map(|ch| face.glyph_index(ch))
            .filter_map(|id| face.glyph_hor_advance(id))
            .map(|v| v as f32 * scale)
            .sum::<f32>()
    };
    for (at, word) in text.split_word_bound_indices() {
        if word.ends_with('\n') {
            emit(start..at, &mut advances);
            start = at + word.len();
            x = 0.;
            continue;
        }
        // Keep words together when possible. Split oversized tokens only at grapheme boundaries.
        let word_width = measure(word);
        if start < at && word_width <= width as f32 && x + word_width > width as f32 {
            emit(start..at, &mut advances);
            start = at;
            x = 0.;
        }
        for (offset, g) in word.grapheme_indices(true) {
            let advance = measure(g);
            if x + advance > width as f32 && start < at + offset {
                emit(start..at + offset, &mut advances);
                start = at + offset;
                x = 0.;
            }
            x += advance;
            advances.extend(std::iter::repeat_n(
                x.round() as i32,
                g.encode_utf16().count(),
            ));
        }
    }
    emit(start..text.len(), &mut advances);
    rows
}

#[test]
fn wrapped_caption_preserves_selection_offsets() {
    let words = "Hello world";
    let wrapped = wrap_caption(words, 14, 55);
    assert_eq!(&words[wrapped[1].bytes.clone()], "world");
    let text = "文字\r\nHello 123\r\ne\u{301}🇨🇳";
    let rows = wrap_caption(text, 13, 1);
    assert_eq!(&text[rows[2].bytes.clone()], "H");
    assert_eq!(&text[rows.last().unwrap().bytes.clone()], "🇨🇳");
    assert_eq!(&text[rows[rows.len() - 2].bytes.clone()], "e\u{301}");
    let rows = wrap_caption(text, 13, 200);
    assert_eq!(rows.len(), 3);
    let line = &rows[1];
    let x = line.metrics.x(6);
    assert_eq!(
        &text[line.bytes.start + line.metrics.nearest(x)..line.bytes.end],
        "123"
    );
}
