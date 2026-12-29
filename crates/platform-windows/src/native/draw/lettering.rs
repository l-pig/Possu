use super::*;
use possu_capture::text::Metrics;
unsafe fn with_font<T>(dc: HDC, m: &Mark, f: impl FnOnce(&[u16]) -> T) -> T {
    let size = ((m.width * m.dpi + 48) / 96).max(1);
    let font = label_font(size, true);
    let old = SelectObject(dc, font);
    let text: Vec<_> = m.text.encode_utf16().collect();
    let result = f(&text);
    SelectObject(dc, old);
    DeleteObject(font);
    result
}
unsafe fn measure(dc: HDC, m: &Mark, units: &[u16]) -> Metrics {
    let mut advances = vec![0; units.len()];
    let mut size = SIZE::default();
    if !units.is_empty() {
        GetTextExtentExPointW(
            dc,
            units.as_ptr(),
            units.len() as i32,
            i32::MAX,
            null_mut(),
            advances.as_mut_ptr(),
            &mut size,
        );
    }
    let height = (m.width * m.dpi + 48) / 96;
    let bounds = area(
        m.start.x,
        m.start.y,
        size.cx.max(1),
        (height * 6 / 5).max(1),
    );
    Metrics::new(bounds, &m.text, &advances)
}
pub(in crate::native) fn text_metrics(dc: HDC, m: &Mark) -> Metrics {
    unsafe { with_font(dc, m, |units| measure(dc, m, units)) }
}
pub(in crate::native) fn text_box(a: Area, dpi: i32) -> Area {
    let px = |n| (n * dpi + 48) / 96;
    area(a.l - px(7), a.t - px(3), a.w() + px(18), a.h() + px(6))
}
pub(super) unsafe fn paint(dc: HDC, m: &Mark, session: Option<&text::TextEdit>) {
    with_font(dc, m, |units| {
        // Align the GDI glyphs with the top of the 1.2-em line box.
        let mut font = TEXTMETRICW::default();
        GetTextMetricsW(dc, &mut font);
        let height = ((m.width * m.dpi + 48) / 96 * 6 / 5).max(1);
        let p = pt(
            m.start.x,
            m.start.y + (height - font.tmHeight) / 2 - height / 10,
        );
        SetTextColor(dc, bgr(m.color));
        SetBkMode(dc, TRANSPARENT as _);
        TextOutW(dc, p.x, p.y, units.as_ptr(), units.len() as _);
        let Some(edit) = session else {
            return;
        };
        let metrics = measure(dc, m, units);
        let a = metrics.bounds;
        let range = edit.range();
        let x = metrics.x(range.start);
        if range.is_empty() {
            let width = (m.dpi / 48).max(1);
            let x = if range.start == m.text.len() {
                x + width
            } else {
                x
            };
            let inset = (m.dpi / 96).min((a.h() - 1) / 2);
            shape(
                dc,
                area(x, a.t + inset, width, a.h() - inset * 2),
                0,
                CAPTURE_FOCUS,
                1,
                Some(CAPTURE_FOCUS),
            );
        } else {
            let saved = SaveDC(dc);
            IntersectClipRect(dc, x, a.t, metrics.x(range.end), a.b);
            SetBkMode(dc, OPAQUE as _);
            SetBkColor(dc, bgr(CAPTURE_FOCUS));
            SetTextColor(dc, bgr(WHITE));
            TextOutW(dc, p.x, p.y, units.as_ptr(), units.len() as _);
            RestoreDC(dc, saved);
        }
    });
}
