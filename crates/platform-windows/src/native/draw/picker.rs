use super::*;
use possu_capture::color::Hsv;

pub(super) fn size_input(e: &mut Editor) {
    let width = e.state.property(true);
    let Some(a) = e.size_box() else {
        return;
    };

    let dpi = e.state.dpi;
    let d = |n: i32| (n * dpi + 48) / 96;
    let edit = e
        .state
        .edit
        .as_ref()
        .filter(|edit| edit.field == Field::Size);
    let hover = a.contains(e.state.cursor);
    let border = if edit.is_some() {
        CAPTURE_FOCUS
    } else if hover {
        0x64748b
    } else {
        0x94a3b8
    };
    raster::rounded(&mut e.frame, a, d(6), border, d(1), WHITE);
    let text = edit.map_or_else(|| width.to_string(), |v| v.text.clone());
    let input = area(a.l + d(3), a.t + d(4), d(27), a.h() - d(8));
    let selected = edit.is_some_and(|v| v.replace);
    if selected {
        shape(
            &mut e.frame,
            input,
            d(3),
            CAPTURE_FOCUS,
            1,
            Some(CAPTURE_FOCUS),
        );
    }
    let center = |x, y| pt(a.l + d(x), a.t + a.h() / 2 + y);
    raster::caption(
        &mut e.frame,
        a,
        center(17, d(1) / 2),
        &text,
        d(13),
        true,
        if selected { WHITE } else { INK },
    );
    raster::caption(
        &mut e.frame,
        a,
        pt(a.l + d(37) + d(1) / 2, a.t + a.h() / 2),
        "px",
        d(11),
        false,
        0x64748b,
    );
    let divider = e.size_divider(a, false);
    shape(
        &mut e.frame,
        area(divider, a.t + d(8), d(1), d(12)),
        0,
        0xcbd5e1,
        1,
        Some(0xcbd5e1),
    );
    if hover && e.state.cursor.x >= divider {
        let y = if e.state.cursor.y < a.t + a.h() / 2 {
            a.t + d(1)
        } else {
            a.t + a.h() / 2
        };
        raster::rounded(
            &mut e.frame,
            area(divider + d(1), y, d(22), a.h() / 2 - d(1)),
            d(3),
            0xf1f5f9,
            1,
            0xf1f5f9,
        );
    }
    raster::stepper(&mut e.frame, area(divider, a.t, d(21), a.h()), dpi, false);
}
pub(super) fn rainbow(e: &mut Editor, opts: Area, color: u32) {
    let p = pt(opts.r - e.state.px(19), opts.t + e.state.px(16));
    let is_shape = e.state.plain_step()
        || e.state
            .options_tool()
            .is_some_and(|t| t.is_shape() || t == Tool::Text);
    if is_shape {
        let separator = area(
            opts.r - e.state.px(36),
            opts.t + e.state.px(9),
            e.state.px(1),
            e.state.px(14),
        );
        raster::rounded(&mut e.frame, separator, 0, 0xd8dbe6, 0, 0xd8dbe6);
    }
    let r = e.state.px(if is_shape { 8 } else { 9 });
    let custom = if let Some(tool) = e.state.options_tool().filter(|t| t.brush()) {
        !tool.palette().contains(&color)
    } else {
        !COLORS.contains(&color)
    };
    let hover = distance(e.state.cursor, p) <= e.state.px(11) as f32;
    let active = e
        .state
        .edit
        .as_ref()
        .is_some_and(|v| v.field != Field::Size);
    if active || custom || hover {
        let (radius, stroke) = (e.state.px(11), e.state.px(1));
        raster::disc(
            &mut e.frame,
            e.state.bounds,
            p,
            radius as f32,
            CAPTURE_FOCUS,
            stroke as f32,
        );
    }
    let stride = e.frame.w;
    let pixels = e.frame.pixels();
    for y in -r..r {
        for x in -r..r {
            let (dx, dy) = (x as f32 + 0.5, y as f32 + 0.5);
            let a = (r as f32 + 0.5 - dx.hypot(dy)).clamp(0., 1.);
            if a > 0. && e.state.bounds.contains(pt(p.x + x, p.y + y)) {
                // Stitch conic-gradient for the custom-color launcher only.
                let stops = [0xef4444, 0xf59e0b, 0x10b981, 0x2563eb, 0x8b5cf6, 0xef4444];
                let t = (dy.atan2(dx) / std::f32::consts::TAU + 0.25).rem_euclid(1.) * 5.;
                let i = (t as usize).min(4);
                let c = blend(stops[i], stops[i + 1], (t.fract() * 255.).round() as u32);
                let pixel = &mut pixels[((p.y + y) * stride + p.x + x) as usize];
                *pixel = blend(*pixel, c, (a * 255.) as u32);
            }
        }
    }
    let inner = r as f32 * if is_shape { 6.5 / 8. } else { 0.72 };
    raster::disc(&mut e.frame, e.state.bounds, p, inner, WHITE, 0.);
    if custom || active || is_shape {
        let swatch = if custom || active { color } else { BRAND };
        raster::disc(
            &mut e.frame,
            e.state.bounds,
            p,
            inner * if is_shape { 5.5 / 6.5 } else { 0.8 },
            swatch,
            0.,
        );
    }
    if hover && !active {
        let a = area(
            opts.r - e.state.px(84),
            if opts.t >= e.state.px(28) {
                opts.t - e.state.px(26)
            } else {
                opts.b + e.state.px(4)
            },
            e.state.px(84),
            e.state.px(22),
        );
        shape(&mut e.frame, a, e.state.px(4), DARK, 1, Some(DARK));
        label(&mut e.frame, a, "自定义颜色", e.state.px(11), WHITE);
    }
}
fn gradient(frame: &mut Surface, a: Area, r: f32, hue: Option<f32>) {
    let stride = frame.w;
    let height = frame.h;
    let pixels = frame.pixels();
    for x in 0..a.w() {
        let s = x as f32 / (a.w() - 1) as f32;
        let hue_color = Hsv { h: s, s: 1., v: 1. }.rgb();
        for y in 0..a.h() {
            if !(0..stride).contains(&(a.l + x)) || !(0..height).contains(&(a.t + y)) {
                continue;
            }
            let dx = (r - x.min(a.w() - 1 - x) as f32 - 0.5).max(0.);
            let dy = (r - y.min(a.h() - 1 - y) as f32 - 0.5).max(0.);
            let alpha = ((r + 0.5 - dx.hypot(dy)).clamp(0., 1.) * 255.) as u32;
            // Round once, exactly like the picker hit test and HEX field.
            let c = if let Some(h) = hue {
                Hsv {
                    h,
                    s,
                    v: 1. - y as f32 / (a.h() - 1) as f32,
                }
                .rgb()
            } else {
                hue_color
            };
            let dst = &mut pixels[((a.t + y) * stride + a.l + x) as usize];
            *dst = blend(*dst, c, alpha);
        }
    }
}
pub(crate) fn properties(e: &mut Editor) {
    let Some(edit) = &e.state.edit else {
        return;
    };
    if edit.field == Field::Size {
        return;
    }

    let d = |v| edit.scale(v);
    let cell = |x, y, w, h| edit.cell(x, y, w, h);
    panel(&mut e.frame, edit.panel, d(96), Panel::Picker);
    label(
        &mut e.frame,
        cell(12, 9, 57, 22),
        "自定义颜色",
        d(11),
        0x191c1e,
    );
    label(
        &mut e.frame,
        cell(117, 9, 96, 22),
        "HSV / RGB / HEX",
        d(10),
        MUTED,
    );
    let a = edit.plane();
    let hue = edit.hue();
    gradient(&mut e.frame, a, d(7) as f32, Some(edit.hsv.h));
    gradient(&mut e.frame, hue, d(5) as f32, None);
    let pos = |n: i32, t: f32| ((n - 1) as f32 * t).round() as i32;
    let p = pt(
        a.l + pos(a.w(), edit.hsv.s),
        a.t + pos(a.h(), 1. - edit.hsv.v),
    );
    let q = pt(hue.l + pos(hue.w(), edit.hsv.h), hue.t + hue.h() / 2);
    raster::disc(
        &mut e.frame,
        e.state.bounds,
        p,
        d(6) as f32,
        MUTED,
        d(1) as f32,
    );
    raster::disc(
        &mut e.frame,
        e.state.bounds,
        p,
        d(5) as f32,
        WHITE,
        d(2) as f32,
    );
    raster::disc(&mut e.frame, e.state.bounds, q, d(6) as f32, WHITE, 0.);
    raster::disc(
        &mut e.frame,
        e.state.bounds,
        q,
        d(6) as f32,
        CAPTURE_FOCUS,
        d(2) as f32,
    );
    let c = edit.hsv.rgb();
    raster::rounded(
        &mut e.frame,
        cell(13, 181, 198, 38),
        d(8),
        0xd6d9e3,
        d(1),
        0xf2f4f6,
    );
    if edit.original().contains(e.state.cursor) {
        shape(
            &mut e.frame,
            edit.original(),
            d(8),
            CAPTURE_FOCUS,
            d(1),
            Some(ACTIVE),
        );
    }
    for (x, name, color, ink) in [
        (22, "原色", edit.before, INK),
        (134, "新色", c, CAPTURE_INK),
    ] {
        raster::rounded(
            &mut e.frame,
            cell(x, 190, 20, 20),
            d(4),
            blend(color, 0xc3c6d7, 179),
            d(1),
            color,
        );
        label(&mut e.frame, cell(x + 25, 186, 22, 13), name, d(10), MUTED);
        label(
            &mut e.frame,
            cell(x + 24, 199, 48, 14),
            &format!("#{color:06X}"),
            d(10),
            ink,
        );
    }
    label(&mut e.frame, cell(103, 181, 18, 38), "→", d(12), MUTED);
    let border = if edit.value().is_none() {
        COLORS[0]
    } else if edit.field == Field::Hex {
        CAPTURE_FOCUS
    } else {
        PANEL
    };
    raster::rounded(&mut e.frame, edit.hex_box(), d(4), border, d(1), 0xf2f4f6);
    label(&mut e.frame, cell(17, 229, 25, 24), "HEX", d(10), MUTED);
    let input = cell(41, 232, 50, 18);
    if edit.field == Field::Hex && edit.replace {
        shape(&mut e.frame, input, d(2), ACTIVE, 1, Some(ACTIVE));
    }
    label(&mut e.frame, input, &format!("#{}", edit.text), d(11), INK);
    let [_, r, g, b] = c.to_be_bytes();
    let Hsv { h, s, v } = edit.hsv;
    label(
        &mut e.frame,
        cell(13, 257, 82, 14),
        &format!("RGB: {r}, {g},"),
        d(10),
        MUTED,
    );
    label(
        &mut e.frame,
        cell(13, 272, 22, 14),
        &b.to_string(),
        d(10),
        MUTED,
    );
    label(
        &mut e.frame,
        cell(100, 257, 92, 14),
        &format!("HSV: {:.0}°, {:.0}%,", h * 360., s * 100.),
        d(10),
        MUTED,
    );
    label(
        &mut e.frame,
        cell(100, 272, 25, 14),
        &format!("{:.0}%", v * 100.),
        d(10),
        MUTED,
    );
    shape(
        &mut e.frame,
        cell(13, 297, 198, 1),
        0,
        PANEL,
        1,
        Some(PANEL),
    );
    let ok = edit.confirm();
    let bg = if edit.value().is_none() {
        MUTED
    } else if ok.contains(e.state.cursor) {
        brand::BRAND_HOVER
    } else {
        BRAND
    };
    raster::rounded(&mut e.frame, ok, d(4), bg, 1, bg);
    if edit.cancel().contains(e.state.cursor) {
        shape(&mut e.frame, edit.cancel(), d(4), ACTIVE, 1, Some(ACTIVE));
    }
    label(&mut e.frame, edit.cancel(), "取消", d(11), MUTED);
    label(
        &mut e.frame,
        ok,
        "确定",
        d(11),
        if edit.value().is_some() {
            ON_BRAND
        } else {
            WHITE
        },
    );
}
