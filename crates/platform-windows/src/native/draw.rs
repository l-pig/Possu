use super::*;
use possu_core::brand::{self, BRAND, CAPTURE_FOCUS, CAPTURE_INK, ON_BRAND};
const INK: u32 = 0x0f172a;
const WHITE: u32 = 0xffffff;
pub use possu_capture::properties::area;
use possu_capture::raster::shape;
pub(super) fn label(frame: &mut Surface, a: Area, s: &str, size: i32, color: u32) {
    let center = pt(a.l + a.w() / 2, a.t + a.h() / 2);
    raster::caption(frame, a, center, s, size, false, color);
}

mod lettering;
pub(super) use lettering::{text_box, text_metrics};
mod picker;
pub(super) use picker::properties;
use possu_capture::raster;
// Paths from the 16-unit Stitch selector. Keep the hollow head transparent.
fn arrow_icon(frame: &mut Surface, p: Point, style: Arrow, dpi: i32, c: u32) {
    let size = (14 * dpi + 48) / 96;
    let scale = size as f32 / 16.;
    let mut layer = |path: &str, width: f32| {
        let mut mask = zeno::Mask::new(path);
        let mut stroke = zeno::Stroke::new(width);
        if width > 0. {
            mask.style(stroke.cap(zeno::Cap::Round).join(zeno::Join::Round));
        }
        let (pixels, _) = mask
            .transform(Some(zeno::Transform::scale(scale, scale)))
            .size(size as u32, size as u32)
            .render();
        paint_mask(frame, p, size, c, &pixels);
    };
    let head = "M13 3L7.5 4.5L11.5 8.5L13 3Z";
    match style {
        Arrow::Solid => {
            layer("M3 13L12 4", 1.8);
            layer(head, 0.);
        }
        Arrow::Curve | Arrow::OpenCurve => {
            layer("M2.5 12.5C5.5 11.5 9.5 8.5 12 4.5", 1.6);
            if style == Arrow::Curve {
                layer("M13 3L8 4.8L11.5 8L13 3Z", 0.);
            } else {
                layer("M8 4.8L13 3L11.5 8", 1.4);
            }
        }
        Arrow::Hollow => {
            layer("M3 13L10.5 5.5", 1.6);
            layer(head, 1.4);
        }
        Arrow::Double => {
            layer("M4 12L12 4", 1.6);
            layer(
                "M13 3L8.5 4.2L11.8 7.5L13 3ZM3 13L7.5 11.8L4.2 8.5L3 13Z",
                0.,
            );
        }
    }
}

fn anchor(frame: &mut Surface, clip: Area, p: Point, dpi: i32) {
    let unit = dpi as f32 / 96.;
    raster::disc(frame, clip, p, 3.5 * unit, WHITE, 0.);
    raster::disc(frame, clip, p, 3.5 * unit, CAPTURE_FOCUS, unit);
}

pub(super) fn step(frame: &mut Surface, sel: Area, m: &Mark, n: usize, selected: bool) {
    let dpi = m.dpi;
    let p = m.start;
    let c = m.color;
    let w = (m.width * dpi + 48) / 96;
    if m.has_leader() {
        raster::arrow(frame, sel, m, w as f32);
        // The badge and its white rim cover the inner edge of the handle.
        if selected {
            anchor(frame, sel, m.arrow_start(), dpi);
        }
    }
    let r = m.radius();
    raster::disc(frame, sel, p, (r + (2 * dpi + 48) / 96) as f32, WHITE, 0.);
    raster::disc(frame, sel, p, r as f32, c, 0.);
    raster::caption(
        frame,
        sel,
        pt(p.x, p.y - dpi / 192),
        &n.to_string(),
        dpi / 8,
        false,
        WHITE,
    );
}
pub fn annotations(
    frame: &mut Surface,
    sel: Area,
    history: &History,
    pending: Option<&Mark>,
    selected: Option<usize>,
    editing: Option<&text::TextEdit>,
) {
    marks(frame, sel, &history.marks, pending, selected, editing, 0);
}

// The cached prefix still contributes to the visible numbering.
pub(super) fn marks(
    frame: &mut Surface,
    sel: Area,
    marks: &[Mark],
    pending: Option<&Mark>,
    selected: Option<usize>,
    editing: Option<&text::TextEdit>,
    mut n: usize,
) -> usize {
    let erasing = pending
        .filter(|m| m.tool == Tool::Eraser)
        .map(|m| possu_capture::eraser::Cut::new(m, sel));
    for (index, m) in marks.iter().chain(pending).enumerate() {
        let dpi = m.dpi;
        let w = (m.width * dpi + 48) / 96;
        match m.tool {
            Tool::Eraser => continue,
            Tool::Pen | Tool::Highlighter => {
                possu_capture::brush::draw_with_cut(frame, sel, m, erasing.as_ref())
            }
            Tool::Rect | Tool::Oval => raster::outline(frame, sel, m, w as f32),
            Tool::Arrow => raster::arrow(frame, sel, m, w as f32),
            Tool::Number => {
                n += 1;
                step(frame, sel, m, n, selected == Some(index));
            }
            Tool::Text => {
                raster::lettering::paint_text(frame, sel, m, editing.filter(|e| e.index == index))
            }
            Tool::Mosaic => possu_capture::mosaic::draw(frame, sel, m),
        }
    }
    n
}
// Stitch dimensions are logical pixels. Keep all selection and export coordinates
// in device pixels, and use the same metrics for hit testing and rendering.
pub(super) const BAR_WIDTH: i32 = 886;
const CENTERS: [i32; 20] = [
    41, 77, 113, 149, 185, 221, 257, 293, 329, 365, 401, 437, 473, 509, 545, 591, 627, 674, 710,
    746,
];
const SETTINGS: [i32; 8] = [21, 47, 73, 116, 138, 160, 182, 204];
const MUTED: u32 = 0x434655;
const PANEL: u32 = 0xcfd1df;
const ACTIVE: u32 = brand::CAPTURE_TINT;
const DARK: u32 = 0x2d3133;
macro_rules! symbol {
    ($name:literal) => {
        possu_core::asset_text!(concat!("assets/material/", $name, ".svg"))
    };
}
static ICONS: std::sync::LazyLock<[&str; 20]> = std::sync::LazyLock::new(|| {
    [
        symbol!("arrow_selector_tool"),
        symbol!("rectangle"),
        symbol!("circle"),
        symbol!("north_east"),
        symbol!("draw"),
        symbol!("ink_highlighter"),
        symbol!("ink_eraser"),
        symbol!("blur_on"),
        symbol!("title"),
        symbol!("looks_one"),
        symbol!("colorize"),
        symbol!("straighten"),
        symbol!("swipe_down"),
        symbol!("videocam"),
        symbol!("document_scanner"),
        symbol!("undo"),
        symbol!("redo"),
        symbol!("keep"),
        symbol!("save"),
        symbol!("close"),
    ]
});
const TIPS: [(&str, &str); 21] = [
    ("选择/移动", "V"),
    ("矩形", "R"),
    ("椭圆", "O"),
    ("箭头", "A"),
    ("蘸水笔", "B"),
    ("荧光笔", "H"),
    ("橡皮擦", "E"),
    ("马赛克", "M"),
    ("文字", "T"),
    ("步骤标注", "N"),
    ("取色器", "I"),
    ("测距", "D"),
    ("长截屏", "L"),
    ("区域录屏", "G"),
    ("识别选区文字并复制", "W"),
    ("撤销", "Ctrl+Z"),
    ("重做", "Ctrl+Y"),
    ("贴图", "F3"),
    ("保存", "Ctrl+S"),
    ("取消", "Esc"),
    ("复制", "Enter"),
];
pub(super) use possu_capture::raster::blend;
pub(super) fn symbol(frame: &mut Surface, svg: &str, center: Point, size: i32, color: u32) {
    let Some((_, path)) = svg.split_once(" d=\"") else {
        return;
    };
    let n = size as u32;
    let scale = size as f32 / 960.;
    let transform = zeno::Transform::scale(scale, scale).then_translate(0., size as f32);
    let data = path.split('"').next().unwrap();
    let (mask, _) = zeno::Mask::new(data)
        .transform(Some(transform))
        .size(n, n)
        .render();
    paint_mask(frame, center, size, color, &mask);
    // The small delete icon in the popup uses the heavier optical weight.
    if svg == symbol!("delete") {
        let (outline, _) = zeno::Mask::new(data)
            .style(zeno::Stroke::new(18.).join(zeno::Join::Round))
            .transform(Some(transform))
            .size(n, n)
            .render();
        paint_mask(frame, center, size, color, &outline);
    }
}
fn paint_mask(frame: &mut Surface, center: Point, size: i32, color: u32, mask: &[u8]) {
    let (w, h) = (frame.w, frame.h);
    let pixels = frame.pixels();
    for (i, &v) in mask.iter().enumerate() {
        let alpha = v as u32;
        let x = center.x - size / 2 + i as i32 % size;
        let y = center.y - size / 2 + i as i32 / size;
        if alpha != 0 && (0..w).contains(&x) && (0..h).contains(&y) {
            let p = &mut pixels[(y * w + x) as usize];
            *p = blend(*p, color, alpha);
        }
    }
}
fn nearest(centers: &[i32], x: i32) -> usize {
    centers
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| (**c - x).abs())
        .unwrap()
        .0
}
pub fn button(x: i32) -> usize {
    if x >= 772 {
        CENTERS.len()
    } else {
        nearest(&CENTERS, x)
    }
}
pub fn option(x: i32) -> usize {
    nearest(&SETTINGS, x)
}
pub(super) fn step_switch(e: &Editor, opts: Area) -> (Area, i32) {
    let (y, w, h, split) = if e.state.plain_step() {
        (2, 91, 28, 51)
    } else {
        (4, 80, 24, 47)
    };
    (
        area(
            opts.l + e.state.px(11),
            opts.t + e.state.px(y),
            e.state.px(w),
            e.state.px(h),
        ),
        opts.l + e.state.px(split),
    )
}
pub(super) fn add_leader_button(e: &Editor, pop: Area) -> Area {
    area(
        pop.l + e.state.px(42),
        pop.t + e.state.px(6),
        e.state.px(49),
        e.state.px(24),
    )
}
pub(super) const MOSAIC_MODES: i32 = 114;
pub(super) fn mosaic_cells(e: &Editor, opts: Area) -> [Area; 5] {
    let d = |x| e.state.px(x);
    [(10, 44), (54, 44), (120, 76), (202, 78), (286, 78)]
        .map(|(x, w)| area(opts.l + d(x), opts.t + d(4), d(w), d(24)))
}
fn mosaic_options(e: &mut Editor, opts: Area) {
    let dpi = e.state.dpi;
    let d = |x| (x * dpi + 48) / 96;
    let cells = mosaic_cells(e, opts);
    let brush = e.state.mosaic_brush;
    raster::rounded(
        &mut e.frame,
        area(opts.l + d(7), opts.t + d(1), d(94), d(30)),
        d(6),
        PANEL,
        d(1),
        0xeceef0,
    );
    let divider = area(opts.l + d(107), opts.t + d(8), d(1), d(16));
    shape(&mut e.frame, divider, 0, PANEL, 1, Some(PANEL));
    for (i, (a, text)) in cells
        .into_iter()
        .zip(["框选", "涂抹", "细 16px", "中 28px", "粗 44px"])
        .enumerate()
    {
        if i >= 2 && !brush {
            break;
        }
        let active = if i < 2 {
            i == usize::from(brush)
        } else {
            e.state.mosaic_width == 2 * (i as i32 - 1)
        };
        if active || a.contains(e.state.cursor) {
            raster::rounded(
                &mut e.frame,
                a,
                d(if i < 2 { 4 } else { 6 }),
                if active { BRAND } else { 0xfff0f7 },
                d(1),
                0xfff0f7,
            );
        }
        let color = if active { 0xc81e6a } else { 0x554248 };
        let mut title = a;
        if i >= 2 {
            let r = 4 + 2 * (i as i32 - 2);
            raster::disc(
                &mut e.frame,
                a,
                pt(a.l + d(8 + r), a.t + a.h() / 2),
                d(r) as f32,
                color,
                0.,
            );
            title.l += d(10 + 2 * r);
        }
        label(
            &mut e.frame,
            title,
            text,
            d(if i < 2 { 12 } else { 11 }),
            color,
        );
    }
}
pub fn option_width_extra(e: &Editor, tool: Tool) -> i32 {
    match tool {
        Tool::Mosaic => MOSAIC_MODES,
        Tool::Arrow => 114,
        Tool::Number if e.state.plain_step() => 104,
        Tool::Number => 222,
        _ => 0,
    }
}
pub fn bars(e: &Editor) -> (Area, Area) {
    let d = |x| e.state.px(x);
    let a = e.state.sel;
    let screen = if let Some(p) = e.state.toolbar {
        e.monitor_at(p)
    } else {
        e.monitor()
    };
    let y = if a.b + d(104) <= screen.b {
        a.b + d(52)
    } else if a.t - d(104) >= screen.t {
        a.t - d(52)
    } else if e
        .state
        .selected
        .is_some_and(|i| e.state.history.marks[i].bounds().b > a.b - d(104))
    {
        a.t + d(56)
    } else {
        a.b - d(52)
    };
    let pos = e.state.toolbar.unwrap_or(pt(a.r - d(BAR_WIDTH), y));
    let x = pos
        .x
        .clamp(screen.l, (screen.r - d(BAR_WIDTH)).max(screen.l));
    let y = pos.y.clamp(screen.t, (screen.b - d(40)).max(screen.t));
    let oy = if y >= screen.t + d(40) {
        y - d(40)
    } else {
        y + d(48)
    };
    let ext = e
        .state
        .options_tool()
        .map(|t| option_width_extra(e, t))
        .unwrap_or(0);
    (area(x, y, d(BAR_WIDTH), d(40)), {
        let w = if e.state.options_tool() == Some(Tool::Eraser) {
            d(438)
        } else if e.state.options_tool().is_some_and(Tool::brush) {
            d(424)
        } else {
            d(ext
                + if e.state.options_tool().is_some_and(Tool::numeric_width) {
                    259
                } else {
                    256
                })
        };
        area((x + d(BAR_WIDTH)).min(screen.r) - w, oy, w, d(32))
    })
}
pub fn quick(a: Area, e: &Editor) -> Area {
    let b = e.monitor_at(pt((a.l + a.r) / 2, (a.t + a.b) / 2));
    let w = e.state.px(e.state.editable().map_or(181, |i| {
        e.state.quick_delete_offset(e.state.history.marks[i].tool) + 105
    }));
    let h = e.state.px(if e.state.options_tool() == Some(Tool::Text) {
        32
    } else {
        36
    });
    if let Some(i) = e.state.editable() {
        let m = &e.state.history.marks[i];
        let mut bounds = if m.tool == Tool::Text {
            text_box(e.mark_bounds(m), e.state.dpi)
        } else {
            m.bounds()
        };
        if m.tool == Tool::Arrow || m.has_leader() {
            for p in m.arrow_path() {
                bounds.l = bounds.l.min(p.x);
                bounds.t = bounds.t.min(p.y);
                bounds.r = bounds.r.max(p.x);
                bounds.b = bounds.b.max(p.y);
            }
        }
        let gap = e.state.px(if e.state.plain_step() {
            14
        } else if m.tool == Tool::Text {
            7
        } else if m.tool.is_shape() {
            9.max((m.width + 1) / 2 + 1)
        } else {
            16
        });
        let (bar, opts) = bars(e);
        let overlaps = |r: Area, q: Area| r.l < q.r && r.r > q.l && r.t < q.b && r.b > q.t;
        let target = if m.tool == Tool::Text { bounds } else { a };
        let cx = (target.l + target.r - w) / 2;
        let above = area(cx, bounds.t - gap - h, w, h);
        let below = area(cx, bounds.b + gap, w, h);
        let left = area(
            bounds.l - gap - w + e.state.px(6),
            a.t - e.state.px(40),
            w,
            h,
        );
        let right = area(bounds.r + gap, a.t - e.state.px(36), w, h);
        let mut candidates = [left, above, below, right];
        if m.tool.is_shape() || m.tool == Tool::Text || e.state.plain_step() {
            candidates = [above, below, left, right];
        } else if distance(m.start, m.end) < e.state.px(48) as f32 {
            let dx = m.end.x - m.start.x;
            let dy = m.end.y - m.start.y;
            candidates = if dx.abs() > dy.abs() {
                if dx > 0 {
                    [left, above, below, right]
                } else {
                    [right, above, below, left]
                }
            } else if dy < 0 {
                [below, left, right, above]
            } else {
                [above, left, right, below]
            };
        }
        for r in candidates {
            let r = area(
                r.l.clamp(b.l, (b.r - w).max(b.l)),
                r.t.clamp(b.t, (b.b - h).max(b.t)),
                w,
                h,
            );
            if !overlaps(r, bounds) && !overlaps(r, bar) && !overlaps(r, opts) {
                return r;
            }
        }
    }
    area(
        ((a.r + a.l - w) / 2).clamp(b.l, (b.r - w).max(b.l)),
        (a.t - e.state.px(39)).clamp(b.t, (b.b - h).max(b.t)),
        w,
        h,
    )
}
// Separable Gaussian approximation to the two elevation layers in the
// prototype. Compute coverage per axis instead of blurring the entire desktop.
fn shadow(frame: &mut Surface, a: Area, dy: i32, sigma: i32, shrink: i32) {
    layer_shadow(frame, a, dy, sigma, shrink, 26., 0);
}
pub(super) fn layer_shadow(
    frame: &mut Surface,
    a: Area,
    dy: i32,
    sigma: i32,
    shrink: i32,
    opacity: f32,
    tint: u32,
) {
    // Approximate a Gaussian with three box filters. For even widths
    // the extra tap in the last pass keeps the kernel centered.
    let span = (sigma as f32 * 1.88).round() as usize;
    let mut weights = vec![1.0f32];
    for taps in [span, span, span + usize::from(span.is_multiple_of(2))] {
        let mut next = vec![0.; weights.len() + taps - 1];
        let mut sum = 0.;
        for (i, v) in next.iter_mut().enumerate() {
            if i < weights.len() {
                sum += weights[i]
            }
            if i >= taps {
                sum -= weights[i - taps]
            }
            *v = sum / taps as f32;
        }
        weights = next;
    }
    let radius = weights.len() as i32 / 2;
    let mut prefix = vec![0.];
    for weight in weights {
        prefix.push(prefix.last().unwrap() + weight);
    }
    let integral = |i: i32| prefix[(i + radius).clamp(0, 2 * radius + 1) as usize];
    let axis = |l: i32, r: i32, limit: i32| (l - radius).max(0)..(r + radius).min(limit);
    let cols: Vec<_> = axis(a.l, a.r, frame.w)
        .map(|x| (x, integral(a.r - shrink - x) - integral(a.l + shrink - x)))
        .collect();
    let (w, h) = (frame.w, frame.h);
    let data = frame.pixels();
    for y in axis(a.t + dy, a.b + dy, h) {
        let alpha = integral(a.b + dy - shrink - y) - integral(a.t + dy + shrink - y);
        for &(x, f) in &cols {
            let index = (y * w + x) as usize;
            // Quantize the filtered coverage before compositing the 8-bit shadow.
            let coverage = (f * alpha * 255.).round();
            let shade = (coverage * opacity / 255.) as u32;
            if shade != 0 {
                data[index] = blend(data[index], tint, shade);
            }
        }
    }
}
enum Panel {
    Main,
    Options,
    Quick,
    Picker,
}
fn panel(frame: &mut Surface, a: Area, dpi: i32, kind: Panel) {
    let d = |v: i32| (v * dpi + 48) / 96;
    let (fill, border, r) = match kind {
        Panel::Main => (WHITE, 0xcbd5e1, 8),
        Panel::Options => (0xf8fafc, 0xe2e8f0, 8),
        Panel::Quick => (0x1e293b, 0x334155, 8),
        Panel::Picker => (0xf9f9fa, 0xced0de, 12),
    };
    if matches!(kind, Panel::Options) {
        layer_shadow(frame, a, d(4), d(6), 0, 0.08 * 255., INK);
    } else {
        shadow(frame, a, d(20), d(25) / 2, d(5));
        shadow(frame, a, d(8), d(5), d(6));
    }
    let u = d(1).max(1);
    raster::rounded(frame, a, d(r), border, u, fill);
}
pub(super) fn overlaps_badge(e: &Editor, a: Area) -> bool {
    a.t < e.state.px(42) && a.l < e.state.sel.l + e.state.px(380)
}
pub(super) fn repair_border(e: &mut Editor, a: Area) {
    let clip = e.state.sel;
    let pad = e.state.px(6);
    if a.l < clip.l + pad || a.t < clip.t + pad || a.r > clip.r - pad || a.b > clip.b - pad {
        border(e);
    }
}
fn border(e: &mut Editor) {
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let u = d(1);
    let a = e.state.sel;
    // The stroke lies inside the crop, even at a monitor edge.
    let inset = u / 2;
    shape(
        &mut e.frame,
        area(
            a.l + inset,
            a.t + inset,
            a.w() - 2 * inset + 1,
            a.h() - 2 * inset + 1,
        ),
        0,
        CAPTURE_FOCUS,
        u,
        None,
    );
    for p in a.handles() {
        shape(
            &mut e.frame,
            area(
                p.x - d(4) + inset,
                p.y - d(4) + inset,
                d(8) - 2 * inset + 1,
                d(8) - 2 * inset + 1,
            ),
            0,
            CAPTURE_FOCUS,
            u,
            Some(WHITE),
        );
    }
}

pub fn controls(e: &mut Editor) {
    border(e);
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let u = d(1);
    let a = e.state.sel;
    let dimensions = format!(
        "{} × {}",
        e.state.logical(a.w()).max(1),
        e.state.logical(a.h()).max(1)
    );
    let extra = (dimensions.chars().count() as i32 - 9).max(0) * 7;
    if e.results.is_some() {
        let x = a.l.min(e.state.bounds.r - d(275 + extra)).max(0);
        let y = (a.t - d(36)).max(0);
        let cell = |l, w| area(x + d(l), y + d(8), d(w), d(20));
        let badge = area(x, y, d(275 + extra), d(36));
        shadow(&mut e.frame, badge, d(4), d(3), u);
        raster::rounded(&mut e.frame, badge, d(8), 0x554248, u, DARK);
        label(
            &mut e.frame,
            cell(10, 67 + extra),
            &dimensions,
            d(11),
            BRAND,
        );
        for (left, w, value) in [
            (78, 12, "|"),
            (90, 21, "按"),
            (132, 69, "识别文字 ·"),
            (244, 27, "退出"),
        ] {
            label(&mut e.frame, cell(left + extra, w), value, d(12), 0xeff1f3);
        }
        for (left, w, key) in [(112, 20, "W"), (201, 36, "Esc")] {
            let cap = cell(left + extra, w);
            raster::rounded(&mut e.frame, cap, d(4), 0x554248, u, 0x191c1e);
            label(&mut e.frame, cap, key, d(11), 0xeff1f3);
        }
    } else {
        let badge = area(
            a.l.min(e.state.bounds.r - d(322 + extra)).max(0),
            (a.t - d(32)).max(0),
            d(322 + extra),
            d(22),
        );
        shadow(&mut e.frame, badge, d(4), d(3), u);
        shadow(&mut e.frame, badge, d(2), d(2), d(2));
        let bg = 0x373a3d;
        let fg = 0xeff1f3;
        raster::rounded(&mut e.frame, badge, d(4), bg, 1, bg);
        // Match the three independently spaced spans and their opacity.
        let mut span = |x, w, text: &str, alpha| {
            label(
                &mut e.frame,
                area(badge.l + d(x), badge.t, d(w), badge.h()),
                text,
                d(11),
                blend(bg, fg, alpha),
            )
        };
        span(10, 65 + extra, &dimensions, 255);
        span(82 + extra, 9, "|", 102);
        if matches!(e.ocr, ocr::Status::Working(_)) {
            span(98 + extra, 214, "按 W 识别文字 · Esc 取消", 204);
            toolbar(e);
            return;
        }
        span(98 + extra, 214, "单击标注选中 · Del 删除 · ESC 取消", 204);
    }
    if !e.state.chosen
        || matches!(
            e.state.drag,
            Some(Drag::New(_) | Drag::Move(..) | Drag::Resize(..) | Drag::Draw)
        )
    {
        return;
    }
    if let Some(i) = e.state.selected {
        let m = &e.state.history.marks[i];
        let a = e.mark_bounds(m);
        let styled = e.state.editable().is_some();
        if styled && (m.tool == Tool::Arrow || m.has_leader()) {
            if m.tool == Tool::Number {
                let r = (m.radius() + d(4)) as f32 - u as f32 * 0.5;
                raster::disc(
                    &mut e.frame,
                    e.state.bounds,
                    m.start,
                    r,
                    CAPTURE_FOCUS,
                    u as f32,
                );
            } else {
                anchor(&mut e.frame, e.state.bounds, m.arrow_start(), dpi);
            }
            anchor(&mut e.frame, e.state.bounds, m.end, dpi);
        } else if e.state.plain_step() {
            let outline = e.state.step_outline(a);
            shape(&mut e.frame, outline, 0, CAPTURE_FOCUS, u, None);
            for p in e
                .state
                .shape_handles(outline)
                .handles()
                .into_iter()
                .step_by(2)
            {
                raster::disc(&mut e.frame, e.state.bounds, p, d(4) as f32, WHITE, 0.);
                raster::disc(
                    &mut e.frame,
                    e.state.bounds,
                    p,
                    d(4) as f32,
                    CAPTURE_FOCUS,
                    d(2) as f32,
                );
            }
        } else if e.state.typing() {
            raster::text_border(
                &mut e.frame,
                e.state.bounds,
                text_box(a, dpi),
                dpi,
                CAPTURE_FOCUS,
            );
        } else if m.tool.is_shape() {
            let corners = e.state.shape_handles(a);
            let radius = d(5) as f32 - u as f32 / 2.;
            for p in corners.handles().into_iter().step_by(2) {
                raster::disc(&mut e.frame, e.state.bounds, p, radius, WHITE, 0.);
                raster::disc(
                    &mut e.frame,
                    e.state.bounds,
                    p,
                    radius,
                    CAPTURE_FOCUS,
                    u as f32,
                );
            }
        } else {
            let outline = area(a.l - d(2), a.t - d(2), a.w() + d(4), a.h() + d(4));
            shape(&mut e.frame, outline, d(12), CAPTURE_FOCUS, u, None);
            for p in outline.handles().into_iter().step_by(2) {
                raster::disc(&mut e.frame, e.state.bounds, p, d(4) as f32, WHITE, 0.);
                raster::disc(
                    &mut e.frame,
                    e.state.bounds,
                    p,
                    d(4) as f32,
                    CAPTURE_FOCUS,
                    u as f32,
                );
            }
        }
        let pop = quick(
            if m.tool == Tool::Number {
                m.badge_bounds()
            } else {
                a
            },
            e,
        );
        panel(&mut e.frame, pop, dpi, Panel::Quick);
        let cell = |x, y, w, h| area(pop.l + d(x), pop.t + d(y), d(w), d(h));
        let text_tool = m.tool == Tool::Text;
        let mid = if text_tool { 16 } else { 18 };
        let center = pt(pop.l + d(18), pop.t + d(mid));
        raster::disc(
            &mut e.frame,
            e.state.bounds,
            center,
            d(10) as f32,
            WHITE,
            0.,
        );
        raster::disc(
            &mut e.frame,
            e.state.bounds,
            center,
            d(7) as f32,
            m.color,
            0.,
        );
        shape(
            &mut e.frame,
            cell(33, mid - 8, 1, 16),
            0,
            0x475569,
            1,
            Some(0x475569),
        );
        if styled {
            if e.state.plain_step() {
                let button = add_leader_button(e, pop);
                raster::caption(
                    &mut e.frame,
                    pop,
                    pt(button.l + button.w() / 2, center.y),
                    "带箭头",
                    d(11),
                    false,
                    0xcbd5e1,
                );
                shape(
                    &mut e.frame,
                    cell(99, 10, 1, 16),
                    0,
                    0x475569,
                    1,
                    Some(0x475569),
                );
            } else if matches!(m.tool, Tool::Arrow | Tool::Number) {
                raster::rounded(
                    &mut e.frame,
                    cell(42, 6, 24, 24),
                    d(4),
                    brand::CAPTURE_TINT_DARK,
                    1,
                    brand::CAPTURE_TINT_DARK,
                );
                arrow_icon(
                    &mut e.frame,
                    pt(pop.l + d(54), pop.t + d(18)),
                    m.arrow,
                    dpi,
                    brand::CAPTURE_ON_DARK,
                );
            }
            let field = e.quick_size_box(pop);
            let divider = e.size_divider(pop, true);
            raster::rounded(&mut e.frame, field, d(4), 0x94a3b8, u, WHITE);
            let center = |x, y| pt(field.l + d(x), pop.t + d(mid) + y);
            raster::caption(
                &mut e.frame,
                pop,
                center(if text_tool { 14 } else { 11 }, -u / 2),
                &m.width.to_string(),
                d(12),
                true,
                INK,
            );
            raster::caption(
                &mut e.frame,
                pop,
                center(
                    if text_tool {
                        32
                    } else if m.width >= 10 {
                        26
                    } else {
                        24
                    },
                    u / 2,
                ),
                "px",
                d(10),
                false,
                0x64748b,
            );
            shape(
                &mut e.frame,
                area(divider, pop.t + d(mid - 5), u, d(10)),
                0,
                0xe2e8f0,
                1,
                Some(0xe2e8f0),
            );
            raster::stepper(
                &mut e.frame,
                area(divider + u, field.t, d(14), field.h()),
                dpi,
                true,
            );
        } else {
            label(
                &mut e.frame,
                cell(34, 2, 31, 32),
                &if m.tool.brush() {
                    ["细", "中", "宽"][(m.width / 2 - 1).clamp(0, 2) as usize].into()
                } else {
                    format!("{}px", m.width)
                },
                d(11),
                WHITE,
            );
        }
        let split = e.state.quick_delete_offset(m.tool);
        let delete_y = pop.t
            + d(if text_tool {
                16
            } else if m.tool.is_shape() {
                17
            } else {
                18
            });
        shape(
            &mut e.frame,
            cell(split, mid - 8, 1, 16),
            0,
            0x475569,
            1,
            Some(0x475569),
        );
        let hover = e.state.cursor.x >= pop.l + d(split) && pop.contains(e.state.cursor);
        symbol(
            &mut e.frame,
            symbol!("delete"),
            pt(pop.l + d(split + 24) + u / 2, delete_y + u / 2),
            d(15),
            0xfca5a5,
        );
        let tint = if hover { 0xfca5a5 } else { 0xf8fafc };
        for (x, text) in [(47, "删除"), (73, "(Del)")] {
            raster::caption(
                &mut e.frame,
                pop,
                pt(
                    pop.l + d(split + x) + if text.is_ascii() { u / 2 } else { 0 },
                    delete_y,
                ),
                text,
                d(11),
                false,
                tint,
            );
        }
    }
    toolbar(e);
}
pub(super) fn toolbar(e: &mut Editor) {
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let u = d(1);
    let (bar, opts) = bars(e);
    let at = |x, y, w, h| area(bar.l + d(x), bar.t + d(y), d(w), d(h));
    // The main toolbar sits above the properties shadow in the Stitch layout.
    if !matches!(e.ocr, ocr::Status::Working(_))
        && e.ruler.is_none()
        && e.sampler.is_none()
        && e.state.options_tool().is_some()
    {
        panel(&mut e.frame, opts, dpi, Panel::Options);
    }
    panel(&mut e.frame, bar, dpi, Panel::Main);
    symbol(
        &mut e.frame,
        symbol!("drag_indicator"),
        pt(bar.l + d(17), bar.t + d(20)),
        d(16),
        0x90929e,
    );
    let hover = if !matches!(e.ocr, ocr::Status::Idle) {
        None
    } else if bar.contains(e.state.cursor) && e.state.cursor.x >= bar.l + d(26) {
        Some(button(e.state.logical(e.state.cursor.x - bar.l)))
    } else {
        None
    };
    for (i, &x) in CENTERS.iter().enumerate() {
        let active = if hover == Some(OCR_BUTTON) || matches!(e.ocr, ocr::Status::Working(_)) {
            i == OCR_BUTTON
        } else if e.ruler.is_some() {
            i == RULER_BUTTON
        } else if e.sampler.is_some() {
            i == SAMPLER_BUTTON
        } else if i == 0 {
            e.state.options_tool().is_none()
        } else {
            i <= TOOLS.len() && e.state.options_tool() == Some(TOOLS[i - 1])
        };
        if active || hover == Some(i) {
            let fill = if active {
                brand::CAPTURE_TINT
            } else {
                0xf1f5f9
            };
            raster::rounded(
                &mut e.frame,
                at(x - 15, 5, 30, 30),
                d(7),
                if active { CAPTURE_FOCUS } else { fill },
                d(1),
                fill,
            );
        }
        let color = if active {
            CAPTURE_INK
        } else if i == REDO_BUTTON && !e.state.history.can_redo()
            || i == UNDO_BUTTON && !e.state.history.can_undo()
        {
            0xb4b5bc
        } else {
            MUTED
        };
        symbol(
            &mut e.frame,
            ICONS[i],
            pt(bar.l + d(x), bar.t + d(20)),
            d(19),
            color,
        );
    }
    if e.results.is_some() {
        let key = at(CENTERS[OCR_BUTTON] + 6, -2, 15, 14);
        raster::rounded(&mut e.frame, key, d(4), 0xdac0c7, u, 0xe6e8ea);
        label(&mut e.frame, key, "W", d(9), 0x554248);
    }
    for x in [568, 650] {
        shape(&mut e.frame, at(x, 11, 1, 18), 0, PANEL, 1, Some(PANEL));
    }
    layer_shadow(&mut e.frame, at(772, 6, 106, 28), d(1), d(1), 0, 13., 0);
    raster::rounded(&mut e.frame, at(772, 6, 106, 28), d(7), BRAND, 1, BRAND);
    symbol(
        &mut e.frame,
        symbol!("check"),
        pt(bar.l + d(792), bar.t + d(20)),
        d(16),
        ON_BRAND,
    );
    label(
        &mut e.frame,
        at(799, 6, 77, 28),
        "复制并完成",
        d(12),
        ON_BRAND,
    );
    if e.ruler.is_some() || e.sampler.is_some() || matches!(e.ocr, ocr::Status::Working(_)) {
        return;
    }
    if e.state.options_tool() == Some(Tool::Eraser) {
        eraser_options(e, opts);
    } else if let Some(tool) = e.state.options_tool().filter(|t| t.brush()) {
        brush_options(e, opts, tool);
    } else if let Some(tool) = e.state.options_tool() {
        let ext = option_width_extra(e, tool);
        if tool.numeric_width() {
            picker::size_input(e);
        }
        let mark = e.state.editable().map(|i| &e.state.history.marks[i]);
        let width = mark.map_or(e.state.width, |m| m.width);
        let color = mark.map_or_else(|| e.state.active_color(), |m| m.color);
        let cell = |x, y, w, h| area(opts.l + d(x), opts.t + d(y), d(w), d(h));
        if tool == Tool::Number {
            let plain = e.state.plain_step();
            let (modes, _) = step_switch(e, opts);
            let bg = if plain { 0xe2e8f0 } else { 0xeef0f1 };
            raster::rounded(&mut e.frame, modes, d(if plain { 6 } else { 4 }), bg, 1, bg);
            let segments = if plain {
                [(13, 38, "普通", true), (51, 47, "带箭头", false)]
            } else {
                [(13, 32, "普通", false), (47, 42, "带箭头", true)]
            };
            for (x, w, text, on) in segments {
                let a = if plain {
                    cell(x, 4, w, 24)
                } else {
                    cell(x, 6, w, 20)
                };
                if on {
                    layer_shadow(&mut e.frame, a, d(1), d(1), 0, 13., 0);
                    raster::rounded(&mut e.frame, a, d(4), WHITE, 1, WHITE);
                }
                raster::caption(
                    &mut e.frame,
                    opts,
                    pt(a.l + a.w() / 2, a.t + a.h() / 2),
                    text,
                    d(if plain { 11 } else { 10 }),
                    false,
                    if plain {
                        if on { INK } else { 0x475569 }
                    } else if on {
                        CAPTURE_INK
                    } else {
                        MUTED
                    },
                );
            }
            shape(
                &mut e.frame,
                cell(if plain { 108 } else { 103 }, 9, 1, 14),
                0,
                PANEL,
                1,
                Some(PANEL),
            );
        }
        if tool == Tool::Mosaic {
            mosaic_options(e, opts);
        } else if ext > 0 && !e.state.plain_step() {
            for (i, style) in Arrow::STYLES.into_iter().enumerate() {
                let x = ext - 96 + i as i32 * 24;
                let a = cell(x - 10, 6, 20, 20);
                let active = mark.map_or(e.state.arrow, |m| m.arrow) == style;
                if active || a.contains(e.state.cursor) {
                    shape(&mut e.frame, a, d(4), ACTIVE, 1, Some(ACTIVE));
                }
                arrow_icon(
                    &mut e.frame,
                    pt(opts.l + d(x), opts.t + d(16)),
                    style,
                    dpi,
                    if active { CAPTURE_INK } else { MUTED },
                );
            }
            shape(
                &mut e.frame,
                cell(ext - 1, 9, 1, 14),
                0,
                PANEL,
                1,
                Some(PANEL),
            );
        }

        if !(tool == Tool::Mosaic && e.state.mosaic_brush) {
            picker::rainbow(e, opts, color);
            let opts = area(
                opts.l + d(ext + if tool.numeric_width() { 3 } else { 0 }),
                opts.t,
                d(223),
                d(32),
            );
            for (i, &x) in SETTINGS.iter().enumerate() {
                if i < 3 && tool.numeric_width() {
                    continue;
                }
                let x = opts.l + d(x);
                let y = opts.t + d(16);
                let (r, color) = if i < 3 {
                    let active = width == 2 + i as i32 * 2;
                    if active {
                        shape(
                            &mut e.frame,
                            area(x - d(10), y - d(10), d(20), d(20)),
                            d(4),
                            ACTIVE,
                            1,
                            Some(ACTIVE),
                        );
                    }
                    (d([2, 4, 5][i]), if active { CAPTURE_INK } else { MUTED })
                } else {
                    let c = COLORS[i - 3];
                    if c == e
                        .state
                        .edit
                        .as_ref()
                        .filter(|edit| edit.field != Field::Size)
                        .map_or(color, |edit| edit.before)
                    {
                        raster::disc(
                            &mut e.frame,
                            e.state.bounds,
                            pt(x, y),
                            d(10) as f32,
                            CAPTURE_FOCUS,
                            d(2) as f32,
                        );
                    }
                    (d(8), c)
                };
                raster::disc(&mut e.frame, e.state.bounds, pt(x, y), r as f32, color, 0.);
            }
            shape(
                &mut e.frame,
                area(opts.l + d(95), opts.t + d(9), u, d(14)),
                0,
                PANEL,
                1,
                Some(PANEL),
            );
        }
    }
    if let Some(i) = hover {
        let (name, key) = TIPS[i];
        let width = 18 + name.chars().count() as i32 * 11 + 12 + key.len() as i32 * 7;
        let x = (CENTERS.get(i).copied().unwrap_or(825) - width / 2).clamp(0, BAR_WIDTH - width);
        let y = if e.state.options_tool().is_some() {
            if opts.t < bar.t && bar.b + d(32) <= e.state.bounds.b {
                50
            } else if opts.t > bar.t && bar.t >= d(28) {
                -28
            } else if opts.t < bar.t {
                -68
            } else {
                86
            }
        } else if bar.t < d(36) {
            44
        } else {
            -32
        };
        shadow(&mut e.frame, at(x, y, width, 22), d(4), d(3), u);
        shape(&mut e.frame, at(x, y, width, 22), d(4), DARK, 1, Some(DARK));
        label(
            &mut e.frame,
            at(x + 4, y, width - key.len() as i32 * 7 - 18, 22),
            name,
            d(11),
            WHITE,
        );
        let k = at(
            x + width - 18 - key.len() as i32 * 7,
            y + 4,
            8 + key.len() as i32 * 7,
            14,
        );
        shape(&mut e.frame, k, d(4), 0x56595b, 1, Some(0x56595b));
        label(&mut e.frame, k, key, d(10), WHITE);
    }
}
pub(super) enum StepHover {
    Hidden,
    Visible(Area, Surface),
}
pub(super) fn step_canvas(e: &Editor) -> bool {
    if e.state.tool != Some(Tool::Number)
        || e.state.drag.is_some()
        || !e.state.chosen
        || e.state.selected.is_some()
        || e.copied.is_some()
    {
        return false;
    }
    let (bar, opts) = bars(e);
    !bar.contains(e.state.cursor) && !opts.contains(e.state.cursor)
}

pub(super) fn loupe(e: &mut Editor, layer: Option<&mut Layer>) {
    if e.results.as_ref().is_some_and(|r| r.cursor(e).is_some()) {
        return;
    }
    let cache = layer.filter(|_| step_canvas(e));
    let dpi = e.state.dpi;
    let d = |x: i32| (x * dpi + 48) / 96;
    let p = e.state.sample_point();
    let a = e.state.sel;
    let fixed = e.state.chosen && e.state.drag.is_none();
    let screen = if fixed {
        e.monitor()
    } else {
        e.cursor_monitor()
    };
    let x = if fixed {
        if e.results.is_some() && a.l - d(144) >= screen.l {
            a.l - d(144)
        } else if a.r + d(144) <= screen.r {
            a.r + d(24)
        } else if a.l - d(144) >= screen.l {
            a.l - d(144)
        } else {
            if let Some(layer) = cache {
                layer.hover = Some(StepHover::Hidden);
            }
            return;
        }
    } else if p.x + d(144) < screen.r {
        p.x + d(20)
    } else {
        p.x - d(140)
    };
    let y = if fixed {
        a.b - d(139)
    } else if p.y + d(186) < screen.b {
        p.y + d(20)
    } else {
        p.y - d(182)
    };
    let y = y.clamp(screen.t, (screen.b - d(163)).max(screen.t));
    let rect = |l, t, w, h| area(x + d(l), y + d(t), d(w), d(h));

    let bounds = rect(0, 0, 120, 163);
    shadow(&mut e.frame, bounds, d(20), d(12), d(5));
    shadow(&mut e.frame, bounds, d(8), d(5), d(6));
    // Cache the background after shadows but before the magnifier. Rounded
    // corners and grid lines must never blend over the previous sample.
    if let Some(layer) = cache {
        layer.hover = Surface::software(bounds.w(), bounds.h()).and_then(|mut image| {
            image
                .copy(&mut e.frame, bounds, 0, 0)
                .then_some(StepHover::Visible(bounds, image))
        });
    }
    loupe_contents(e, bounds);
}

pub(super) fn loupe_contents(e: &mut Editor, bounds: Area) {
    let (x, y) = (bounds.l, bounds.t);
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let rect = |l, t, w, h| area(x + d(l), y + d(t), d(w), d(h));
    let p = e.state.sample_point();
    let Some(color) = e.source.sample(p) else {
        return;
    };
    let u = d(1);
    let size = d(120);
    shape(
        &mut e.frame,
        rect(0, 0, 120, 163),
        d(8),
        0xc3c6d7,
        u,
        Some(DARK),
    );
    possu_capture::scale::magnify(
        e.source.rgb(),
        (e.source.w, e.source.h),
        p,
        &mut e.frame,
        area(x, y, size, size),
        u,
        d(7),
    );
    let coords = format!("{},{}", p.x + e.origin.x, p.y + e.origin.y);
    let rgb = format!("{}, {}, {}", color >> 16, color >> 8 & 255, color & 255);
    label(
        &mut e.frame,
        rect(4, 124, 112, 16),
        &format!("RGB {rgb}"),
        d(11),
        WHITE,
    );
    label(
        &mut e.frame,
        rect(4, 140, 112, 16),
        &format!("#{color:06X} {coords}"),
        d(10),
        brand::CAPTURE_ON_DARK,
    );
    let (w, h) = (e.frame.w, e.frame.h);
    let px = e.frame.pixels();
    for j in u..size - u {
        for i in u..size - u {
            if (i % d(10) < u || j % d(10) < u)
                && (0..w).contains(&(x + i))
                && (0..h).contains(&(y + j))
            {
                let v = &mut px[((y + j) * w + x + i) as usize];
                *v = blend(*v, WHITE, 56);
            }
        }
    }
    shape(&mut e.frame, rect(55, 55, 11, 11), 0, INK, u, None);
    shape(&mut e.frame, rect(56, 56, 9, 9), 0, WHITE, u, None);
}

fn brush_options(e: &mut Editor, opts: Area, tool: Tool) {
    let settings = e.state.brush_settings();
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let cell = |x, y, w, h| area(opts.l + d(x), opts.t + d(y), d(w), d(h));
    let center = |x| pt(opts.l + d(x), opts.t + d(16));
    for (i, c) in tool.palette().into_iter().enumerate() {
        let p = center(16 + i as i32 * 22);
        if c == settings.color {
            raster::disc(
                &mut e.frame,
                opts,
                p,
                d(11) as f32,
                CAPTURE_FOCUS,
                d(2) as f32,
            );
        }
        raster::disc(&mut e.frame, opts, p, d(8) as f32, c, 0.);
    }
    picker::rainbow(e, cell(0, 0, 124, 32), settings.color);
    for x in [122, 307] {
        raster::rounded(&mut e.frame, cell(x, 8, 1, 16), 0, 0xcbd5e1, 0, 0xcbd5e1);
    }
    let names = if tool == Tool::Highlighter {
        ["窄条", "标准平头", "宽幅色带"]
    } else {
        ["极细针锋", "标准蘸水", "弹性宽锋"]
    };
    raster::rounded(
        &mut e.frame,
        cell(131, 3, 168, 26),
        d(6),
        0xeef2f6,
        0,
        0xeef2f6,
    );
    for (i, name) in names.iter().enumerate() {
        let active = settings.width == 2 + 2 * i as i32;
        let box_area = cell(133 + i as i32 * 56, 5, 52, 22);
        if active {
            raster::rounded(&mut e.frame, box_area, d(4), CAPTURE_FOCUS, d(1), ACTIVE);
        }
        label(
            &mut e.frame,
            box_area,
            name,
            d(11),
            if active { CAPTURE_INK } else { MUTED },
        );
    }
    if matches!(e.state.drag, Some(Drag::Flex(_))) || cell(340, 0, 84, 32).contains(e.state.cursor)
    {
        label(
            &mut e.frame,
            cell(313, 4, 30, 24),
            &format!("{:.1}", settings.flex as f32 / 10.),
            d(11),
            INK,
        );
    } else {
        label(&mut e.frame, cell(316, 4, 24, 24), "压感", d(11), MUTED);
    }
    let x = (settings.flex as i32 - 4) * 6;
    raster::rounded(&mut e.frame, cell(346, 14, 72, 4), d(2), PANEL, 0, PANEL);
    raster::rounded(
        &mut e.frame,
        cell(346, 14, x, 4),
        d(2),
        CAPTURE_FOCUS,
        0,
        CAPTURE_FOCUS,
    );
    raster::disc(
        &mut e.frame,
        opts,
        center(346 + x),
        d(6) as f32,
        CAPTURE_FOCUS,
        0.,
    );
}

#[test]
fn brush_labels_use_embedded_harmony_without_clipping() {
    for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
        let px = |v| (v * dpi + 48) / 96;
        for text in [
            "极细针锋",
            "标准蘸水",
            "弹性宽锋",
            "窄条",
            "标准平头",
            "宽幅色带",
            "压感",
            "1.6",
            "细",
            "中",
            "宽",
            "仅擦除画笔/荧光笔",
            "复制并完成",
            "自定义颜色",
            "直径",
        ] {
            let (w, h, size) = match text {
                "压感" => (24, 24, 11),
                "直径" => (24, 16, 11),
                "1.6" => (30, 24, 11),
                "仅擦除画笔/荧光笔" => (108, 20, 11),
                "复制并完成" => (77, 28, 12),
                "自定义颜色" => (57, 22, 11),
                _ => (52, 22, 11),
            };
            let cell = area(8, 8, px(w), px(h));
            let full = area(0, 0, cell.r + 8, cell.b + 8);
            let mut frame = Surface::new(full.w(), full.h()).unwrap();
            frame.pixels().fill(WHITE);
            label(&mut frame, full, text, px(size), 0);
            let expected = frame.pixels().to_vec();
            let shades = expected
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            assert!(shades.len() > 8, "{text} at {dpi} DPI needs smooth edges");
            frame.pixels().fill(WHITE);
            label(&mut frame, cell, text, px(size), 0);
            assert!(frame.pixels() == expected, "{text} clipped at {dpi} DPI");
        }
    }
}

fn eraser_options(e: &mut Editor, opts: Area) {
    let d = |v| e.state.px(v);
    let cell = |x, y, w, h| area(opts.l + d(x), opts.t + d(y), d(w), d(h));
    let size = e.state.eraser_size;
    raster::rounded(
        &mut e.frame,
        cell(8, 3, 142, 26),
        d(6),
        0xe2e8f0,
        0,
        0xe2e8f0,
    );
    for (i, (n, name)) in [(12, "小 12"), (24, "中 24"), (40, "大 40")]
        .into_iter()
        .enumerate()
    {
        let button = cell(10 + i as i32 * 47, 5, 44, 22);
        if n == size {
            raster::rounded(&mut e.frame, button, d(4), CAPTURE_FOCUS, d(1), WHITE);
        }
        label(
            &mut e.frame,
            button,
            name,
            d(11),
            if n == size { CAPTURE_INK } else { 0x475569 },
        );
    }
    for x in [158, 313] {
        raster::rounded(&mut e.frame, cell(x, 8, 1, 16), 0, 0xcbd5e1, 0, 0xcbd5e1);
    }
    label(&mut e.frame, cell(167, 8, 24, 16), "直径", d(11), 0x64748b);
    let x = ((size - 8) * 72 + 28) / 56;
    raster::rounded(
        &mut e.frame,
        cell(197, 14, 72, 4),
        d(2),
        0xcbd5e1,
        0,
        0xcbd5e1,
    );
    raster::rounded(
        &mut e.frame,
        cell(197, 14, x, 4),
        d(2),
        CAPTURE_FOCUS,
        0,
        CAPTURE_FOCUS,
    );
    let p = pt(opts.l + d(197 + x), opts.t + d(16));
    raster::disc(&mut e.frame, opts, p, d(6) as f32, WHITE, 0.);
    raster::disc(&mut e.frame, opts, p, d(4) as f32, CAPTURE_FOCUS, 0.);
    label(
        &mut e.frame,
        cell(275, 8, 30, 16),
        &format!("{size}px"),
        d(11),
        INK,
    );
    let hint = cell(322, 6, 108, 20);
    raster::rounded(&mut e.frame, hint, d(4), ACTIVE, 0, ACTIVE);
    label(&mut e.frame, hint, "仅擦除画笔/荧光笔", d(11), CAPTURE_INK);
}

// Editor chrome only: the pointer hotspot is the center of the physical erasure.
pub(super) fn mosaic_ring(e: &mut Editor) {
    let p = e.state.pending.as_ref().map_or(e.state.cursor, |m| m.end);
    brush_ring(e, possu_capture::mosaic::diameter(e.state.mosaic_width), p);
}
pub(super) fn brush_ring(e: &mut Editor, diameter: i32, p: Point) {
    let scale = e.state.dpi as f32 / 96.;
    let radius = diameter as f32 * scale * 0.5;
    let dashes = (std::f32::consts::TAU * radius / (9. * scale)).round();
    let extent = (radius + scale + 1.).ceil() as i32;
    let clip = e.state.sel;
    let stride = e.frame.w;
    let pixels = e.frame.pixels();
    for y in (p.y - extent).max(clip.t)..(p.y + extent).min(clip.b) {
        for x in (p.x - extent).max(clip.l)..(p.x + extent).min(clip.r) {
            let dx = (x - p.x) as f32 + 0.5;
            let dy = (y - p.y) as f32 + 0.5;
            let delta = dx.hypot(dy) - radius;
            let pixel = &mut pixels[(y * stride + x) as usize];
            let fill = (0.5 - delta).clamp(0., 1.);
            *pixel = blend(*pixel, BRAND, (fill * 41.).round() as u32);
            let border = (0.75 * scale + 0.5 - delta.abs()).clamp(0., 1.);
            if border > 0. && (dy.atan2(dx) / std::f32::consts::TAU * dashes).rem_euclid(1.) < 0.5 {
                *pixel = blend(*pixel, CAPTURE_FOCUS, (border * 255.).round() as u32);
            }
        }
    }
}

// The sampler reads the immutable desktop image, even under the editor chrome.
pub(super) fn sample_loupe(e: &mut Editor, mode: Sampler) {
    let dpi = e.state.dpi;
    let d = |v: i32| (v * dpi + 48) / 96;
    let p = e.state.sample_point();
    let screen = e.cursor_monitor();
    let hint = match mode {
        Sampler::Editor => "左键应用 · Shift复制 · ↑↓←→微调 · Esc取消",
        Sampler::Standalone => "左键复制HEX · ↑↓←→微调 · Esc取消",
    };
    let w = d(if mode == Sampler::Editor { 216 } else { 182 });
    let x = if p.x + d(20) + w <= screen.r {
        p.x + d(20)
    } else {
        p.x - d(20) - w
    };
    let x = x.clamp(screen.l, (screen.r - w).max(screen.l));
    let h = d(183);
    let y = if p.y + d(20) + h <= screen.b {
        p.y + d(20)
    } else {
        p.y - d(20) - h
    };
    let y = y.clamp(screen.t, (screen.b - h).max(screen.t));
    let l = if x < p.x { x + w - d(120) } else { x };
    let cell = |a, b, c, f| area(l + d(a), y + d(b), d(c), d(f));
    let panel = cell(0, 0, 120, 163);
    let bg = 0x1e293b;
    let Some(src) = possu_capture::pixels::Image::of(&mut e.source) else {
        return;
    };
    let Some(color) = src.sample(p) else {
        return;
    };
    shadow(&mut e.frame, panel, d(8), d(5), d(6));
    raster::rounded(&mut e.frame, panel, d(8), PANEL, d(1), bg);
    let (stride, height) = (e.frame.w, e.frame.h);
    let pixels = e.frame.pixels();
    // Use a symmetric odd grid. Round cell boundaries independently at fractional DPI.
    for j in 0..15 {
        for i in 0..15 {
            let c = src.sample(pt(p.x + i - 7, p.y + j - 7)).unwrap_or(bg);
            let (left, right) = (l + d(i * 8), l + d((i + 1) * 8));
            let (top, bottom) = (y + d(j * 8), y + d((j + 1) * 8));
            for row in top.max(0)..bottom.min(height) {
                for col in left.max(0)..right.min(stride) {
                    let edge = col == left || row == top || col == right - 1 || row == bottom - 1;
                    pixels[(row * stride + col) as usize] = if edge && i == 7 && j == 7 {
                        if (row + col) % 2 == 0 { WHITE } else { INK }
                    } else if row == top || col == left {
                        blend(c, INK, 38)
                    } else {
                        c
                    };
                }
            }
        }
    }
    let coords = format!(
        "#{:06X} · ({},{})",
        color,
        p.x + e.origin.x,
        p.y + e.origin.y
    );
    label(
        &mut e.frame,
        cell(1, 122, 118, 18),
        &coords,
        d(if coords.len() > 21 { 9 } else { 10 }),
        brand::CAPTURE_ON_DARK,
    );
    label(
        &mut e.frame,
        cell(2, 140, 116, 18),
        &format!(
            "RGB {}, {}, {}",
            color >> 16,
            (color >> 8) & 255,
            color & 255
        ),
        d(11),
        WHITE,
    );
    let strip = area(x, y + d(163), w, d(20));
    raster::rounded(&mut e.frame, strip, d(4), bg, 0, bg);
    label(&mut e.frame, strip, hint, d(10), WHITE);
}

pub(super) fn copied(e: &mut Editor, color: u32) {
    let s = e.cursor_monitor();
    let d = |v| e.state.px(v);
    let a = area(s.l + (s.w() - d(120)) / 2, s.t + d(24), d(120), d(28));
    raster::rounded(&mut e.frame, a, d(6), DARK, 0, DARK);
    label(
        &mut e.frame,
        a,
        &format!("已复制 #{color:06X}"),
        d(12),
        WHITE,
    );
}
