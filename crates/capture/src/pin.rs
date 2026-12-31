//! Transparent physical-pixel pin. The source image is borrowed and never modified.
use crate::{
    model::{Area, Point, pt},
    overlay,
    properties::area,
    raster::{self, Canvas, shape},
    screen::{self, Display},
};
use cpui_render::{Color, FontSet, Renderer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::{CursorIcon, Window, WindowId, WindowLevel},
};
use zeno::PathBuilder;

struct Surface {
    w: i32,
    h: i32,
    data: Vec<u32>,
}
impl Canvas for Surface {
    fn dimensions(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    fn pixels(&mut self) -> &mut [u32] {
        &mut self.data
    }
}
impl Surface {
    fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let n = (w as usize).checked_mul(h as usize)?;
        let mut data = Vec::new();
        data.try_reserve_exact(n).ok()?;
        data.resize(n, 0);
        Some(Self { w, h, data })
    }
}
fn label(frame: &mut Surface, a: Area, s: &str, size: i32, color: u32) {
    raster::caption(
        frame,
        a,
        pt(a.l + a.w() / 2, a.t + a.h() / 2),
        s,
        size,
        false,
        color,
    );
}
struct Image<'a> {
    pixels: &'a [u32],
    w: i32,
    h: i32,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    Through,
    Restored,
}
const NOTICE: Duration = Duration::from_millis(2500);
#[derive(Clone, Copy)]
struct Layout {
    // Screen coordinates, including negative origins on secondary monitors.
    image: Area,
    screen: Area,
    dpi: i32,
}
impl Layout {
    fn px(self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    fn current(image: Area, displays: &[Display]) -> Self {
        let display = screen::display_for(displays, image).unwrap_or(Display {
            rect: image,
            dpi: 96,
        });
        Self {
            image,
            screen: display.rect,
            dpi: display.dpi,
        }
    }
    fn badge(self) -> Area {
        let a = self.image;
        let s = self.screen;
        let (w, h, gap) = (self.px(176), self.px(24), self.px(6));
        let outside = a.t >= s.t + self.px(32);
        let x = a.r - w - if outside { 0 } else { gap };
        let y = if outside {
            a.t - self.px(29)
        } else if a.h() < h + 2 * gap {
            a.b + gap
        } else {
            a.t + gap
        };
        area(
            x.clamp(s.l, (s.r - w).max(s.l)),
            y.clamp(s.t, (s.b - h).max(s.t)),
            w,
            h,
        )
    }
    // Coordinates relative to the image, so moving across the safe margin
    // invalidates the translated layer even when the toolbar hasn't moved.
    fn marker(self) -> (Area, bool) {
        let a = self.image;
        let s = self.screen;
        let d = |n| self.px(n);
        let inside = a.l < s.l + d(24) || a.t < s.t + d(24);
        let (x, y) = if inside {
            (d(6), d(6))
        } else {
            (-d(11), -d(11))
        };
        let size = d(22);
        let fit = |pos: i32, start: i32, end: i32| pos.clamp(start, (end - size).max(start));
        (
            area(
                fit(a.l + x, s.l, s.r) - a.l,
                fit(a.t + y, s.t, s.b) - a.t,
                size,
                size,
            ),
            inside,
        )
    }
    fn zoom(self, p: Point, w: i32, h: i32) -> Area {
        let a = self.image;
        let offset = |n: i32, old: i32, new: i32| {
            (n.clamp(0, old) as f64 * new as f64 / old as f64).round() as i32
        };
        let x = p.x.clamp(a.l, a.r) - offset(p.x - a.l, a.w(), w);
        let y = p.y.clamp(a.t, a.b) - offset(p.y - a.t, a.h(), h);
        area(x, y, w, h)
    }
}

fn local(a: Area, origin: Area) -> Area {
    area(a.l - origin.l, a.t - origin.t, a.w(), a.h())
}

// Source-over with premultiplied BGRA.
fn over(bg: u32, color: u32, alpha: u32) -> u32 {
    let a = alpha + ((bg >> 24) * (255 - alpha) + 127) / 255;
    (a << 24) | raster::blend(bg, color, alpha)
}

// Keep the permanent marker and the transient toolbar on the same vector artwork.
fn pin_glyph(size: i32, mut put: impl FnMut(i32, i32, u32)) {
    let icon = "M9.8 2.2L13.8 6.2L12.4 7.6L11.2 7.2L8.6 9.8L9.2 12.2L7.8 13.6L5.4 11.2L2.4 14.2L1.8 13.6L4.8 10.6L2.4 8.2L3.8 6.8L6.2 7.4L8.8 4.8L8.4 3.6Z";
    let scale = size as f32 / 16.;
    let (mask, pos) = zeno::Mask::new(icon)
        .transform(Some(zeno::Transform::scale(scale, scale)))
        .render();

    for (i, v) in mask.into_iter().enumerate() {
        put(
            pos.left + i as i32 % pos.width as i32,
            pos.top + i as i32 / pos.width as i32,
            v as u32,
        );
    }
}

fn badge(
    frame: &mut Surface,
    a: Area,
    dpi: i32,
    zoom: f64,
    opacity: u32,
    mode: Mode,
) -> Option<()> {
    let d = |v| (v * dpi + 48) / 96;
    let mut tile = Surface::new(a.w(), a.h())?;
    tile.pixels().fill(0x1e293b);
    let button = if mode == Mode::Normal {
        area(d(65), d(2), d(81), d(20))
    } else {
        area(d(2), d(2), d(144), a.h() - d(4))
    };
    shape(&mut tile, button, d(4), 0xff7eb6, d(1), Some(0xffeaf2));
    let title = match mode {
        Mode::Normal => "鼠标穿透",
        Mode::Through => "穿透中 · 鼠标直达下层",
        Mode::Restored => "已恢复贴图交互",
    };
    if mode == Mode::Normal {
        shape(
            &mut tile,
            area(d(72), d(5), d(10), d(14)),
            d(5),
            0xe11d74,
            d(1),
            None,
        );
        shape(
            &mut tile,
            area(d(76), d(8), d(1), d(4)),
            0,
            0xe11d74,
            d(1),
            Some(0xe11d74),
        );
    }
    let mut text = button;
    if mode == Mode::Normal {
        text.l += d(16);
    }
    label(&mut tile, text, title, d(11), 0xe11d74);
    if mode == Mode::Normal {
        pin_glyph(d(12), |x, y, alpha| {
            tile.data[((d(6) + y) * a.w() + d(9) + x) as usize] =
                raster::blend(0x1e293b, possu_core::brand::CAPTURE_ON_DARK, alpha);
        });
        label(
            &mut tile,
            area(d(25), -d(1), d(32), a.h()),
            &format!("{:.0}%", zoom * 100.),
            d(11),
            0xf8fafc,
        );
        shape(
            &mut tile,
            area(d(61), d(7), d(1), d(10)),
            0,
            0x485569,
            1,
            Some(0x485569),
        );
    }
    label(
        &mut tile,
        area(d(153), -d(1), d(14), a.h()),
        "×",
        d(12),
        0xcbd5e1,
    );
    let mut path = Vec::new();
    let r = d(6) as f32;
    path.add_round_rect((0., 0.), a.w() as f32, a.h() as f32, r, r);
    let (mask, _) = zeno::Mask::new(&path[..])
        .size(a.w() as u32, a.h() as u32)
        .render();
    let src = tile.pixels();
    let pitch = frame.w;
    let dst = frame.pixels();
    for (i, &v) in mask.iter().enumerate() {
        let (x, y) = (i as i32 % a.w(), i as i32 / a.w());
        let pixel = &mut dst[((a.t + y) * pitch + a.l + x) as usize];
        let c = if x.min(y).min(a.w() - 1 - x).min(a.h() - 1 - y) < d(1) {
            0x424c5a
        } else {
            src[i]
        };
        *pixel = over(*pixel, c, v as u32 * opacity * 235 / (255 * 255));
    }
    Some(())
}

// Integral of three equal box filters, evaluated at pixel centers.
// The CSS blur radius is twice sigma. Skip the opaque image interior.
fn shadow(frame: &mut Surface, a: Area, clip: Area, dy: i32, sigma: i32, opacity: f32) {
    let radius = 3 * sigma;
    let integral = |i: i32| {
        let t = 1.5 + (i as f32 - 0.5) / (2 * sigma) as f32;
        match t {
            ..=0. => 0.,
            ..1. => t.powi(3) / 6.,
            ..2. => (t.powi(3) - 3. * (t - 1.).powi(3)) / 6.,
            ..3. => 1. - (3. - t).powi(3) / 6.,
            _ => 1.,
        }
    };
    let opacity = opacity.round() as u32;
    let tint = |c: u32| (c * opacity + 127) / 255;
    let channels = [tint(42), tint(23), tint(15), opacity];
    let left = (a.l - radius).max(0);
    let right = (a.r + radius).min(frame.w);
    if left >= right {
        return;
    }
    let cols: Vec<_> = (left..right)
        .map(|x| integral(a.r - x) - integral(a.l - x))
        .collect();
    let pitch = frame.w;
    let bottom = (a.b + dy + radius).min(frame.h);
    let data = frame.pixels();
    for y in (a.t + dy - radius).max(0)..bottom {
        let alpha = integral(a.b + dy - y) - integral(a.t + dy - y);
        let row = &mut data[(y * pitch) as usize..((y + 1) * pitch) as usize];
        let mut paint = |start: i32, end: i32| {
            for x in start..end {
                let v = cols[(x - left) as usize] * alpha;
                let coverage = (v * 255.).ceil() as u32 + 1;
                let alpha = (opacity * coverage) >> 8;
                if alpha > 0 {
                    let pixel = &mut row[x as usize];
                    let mut result = 0;
                    for (i, c) in channels.iter().enumerate() {
                        let dest = (*pixel >> (8 * i)) & 255;
                        let value = ((*c * coverage) >> 8) + (dest * (255 - alpha)).div_ceil(255);
                        result |= value << (8 * i);
                    }
                    *pixel = result;
                }
            }
        };
        if (clip.t..clip.b).contains(&y) {
            paint(left, clip.l.min(right));
            paint(clip.r.max(left), right);
        } else {
            paint(left, right);
        }
    }
}

fn marker(frame: &mut Surface, layout: Layout, content: Area, toolbar_opacity: u32, mode: Mode) {
    use possu_core::brand::{BRAND, CAPTURE_FOCUS};
    let d = |n| layout.px(n);
    let (offset, inset) = layout.marker();
    let n = offset.w();
    let a = area(content.l + offset.l, content.t + offset.t, n, n);
    if a.l < 0 || a.t < 0 || a.r > frame.w || a.b > frame.h {
        return;
    }
    let tag = local(layout.badge(), layout.image);
    let crowded = layout.image.w() < d(210)
        || (offset.r + d(8) > tag.l && offset.l < tag.r && offset.b > tag.t && offset.t < tag.b);
    let opacity = if crowded { 255 - toolbar_opacity } else { 255 };
    if opacity == 0 {
        return;
    }
    let through = mode == Mode::Through;
    if !inset && !through {
        shadow(frame, a, content, d(2), d(3), 0.12 * opacity as f32);
    }
    // Sample the displayed corner, not the desktop behind the transparent window.
    let mut light = 0u32;
    let mut count = 0;
    for y in content.t.max(0)..(content.t + n).min(content.b).min(frame.h) {
        for x in content.l.max(0)..(content.l + n).min(content.r).min(frame.w) {
            let c = frame.data[(y * frame.w + x) as usize];
            light += ((c >> 16) & 255) * 3 + ((c >> 8) & 255) * 6 + (c & 255);
            count += 1;
        }
    }
    let dark = light < count * 1280 && !through;
    let fill = if through {
        0xfff0f7
    } else if dark {
        0x1e293b
    } else {
        0xffffff
    };
    let glyph = if dark { BRAND } else { CAPTURE_FOCUS };
    let mut path = Vec::new();
    let r = d(6) as f32;
    path.add_round_rect((0., 0.), n as f32, n as f32, r, r);
    let (mask, _) = zeno::Mask::new(&path[..]).size(n as u32, n as u32).render();
    let stroke = layout.dpi as f32 / 96. * if through { 1.5 } else { 1. };
    let mut rim = Vec::new();
    let side = n as f32 - stroke;
    rim.add_round_rect(
        (stroke / 2., stroke / 2.),
        side,
        side,
        r - stroke / 2.,
        r - stroke / 2.,
    );
    let mut outline = zeno::Stroke::new(stroke);
    let dash = [d(5) as f32, d(3) as f32];
    if through {
        outline.dash(&dash, 0.);
    }
    let (border, _) = zeno::Mask::new(&rim[..])
        .size(n as u32, n as u32)
        .style(&outline)
        .render();
    let pitch = frame.w;
    let mut put = |x, y, c, alpha: u32| {
        let pixel = &mut frame.data[((a.t + y) * pitch + a.l + x) as usize];
        *pixel = over(*pixel, c, alpha * opacity / 255);
    };
    for (i, (&v, &edge)) in mask.iter().zip(&border).enumerate() {
        let c = if through {
            raster::blend(fill, CAPTURE_FOCUS, edge as u32)
        } else {
            raster::blend(fill, 0x0f172a, edge as u32 * 36 / 255)
        };
        put(
            i as i32 % n,
            i as i32 / n,
            c,
            if inset {
                v as u32 * 217 / 255
            } else {
                v as u32
            },
        );
    }
    let gap = (n - d(12)) / 2;
    pin_glyph(d(12), |x, y, alpha| put(gap + x, gap + y, glyph, alpha));
}

struct Layer {
    frame: Surface,
    bounds: Area,
    content: Area,
    badge: Option<Area>,
}
impl Layer {
    fn render(
        image: &Image<'_>,
        layout: Layout,
        zoom: f64,
        opacity: u32,
        mode: Mode,
    ) -> Option<Self> {
        let a = layout.image;
        let d = |n| layout.px(n);
        let b = layout.badge();
        let pad = d(48);
        let left = (a.l - pad).min(b.l - d(18));
        let top = (a.t - pad).min(b.t - d(18));
        let right = (a.r + pad).max(b.r + d(18));
        let bottom = (a.b + pad + d(12)).max(b.b + d(22));
        let mut bounds = area(left, top, right - left, bottom - top);
        // Avoid allocating a giant desktop-sized buffer at high wheel zoom.
        if bounds.w() as i64 * bounds.h() as i64 > 32_000_000 {
            // Restrict large zooms to the visible desktop and the badge.
            let screen = layout.screen;
            bounds = Area {
                l: left.max(screen.l - pad).min(b.l - d(18)),
                t: top.max(screen.t - pad).min(b.t - d(18)),
                r: right.min(screen.r + pad).max(b.r + d(18)),
                b: bottom.min(screen.b + pad).max(b.b + d(22)),
            };
            if i64::from(bounds.w()) * i64::from(bounds.h()) > 64_000_000 {
                return None;
            }
        }
        let mut frame = Surface::new(bounds.w(), bounds.h())?;
        let content = local(a, bounds);
        let tag = local(b, bounds);

        let strength = 0.6 + 0.4 * opacity as f32 / 255.;
        shadow(&mut frame, content, content, d(12), d(16), 36. * strength);
        shadow(&mut frame, content, content, d(2), d(4), 20. * strength);
        if opacity != 0 {
            shadow(&mut frame, tag, content, d(4), d(6), 0.18 * opacity as f32);
        }
        if !crate::scale::fit(
            image.pixels,
            (image.w, image.h),
            &mut frame,
            content,
            content,
        ) {
            return None;
        }
        let pixels = frame.pixels();
        let unit = d(1);
        let screen = layout.screen;
        // The temporary brand ring follows the prototype's border-box. Once
        // faded, keep the permanent two-tone rim outside all source pixels
        // except on the exact screen boundary. Never hide a tiny selection.
        let inset = if a.w().min(a.h()) > 4 * unit { unit } else { 0 };
        let edge = area(
            content.l + if a.l == screen.l { inset } else { 0 },
            content.t + if a.t == screen.t { inset } else { 0 },
            content.w() - inset * ((a.l == screen.l) as i32 + (a.r == screen.r) as i32),
            content.h() - inset * ((a.t == screen.t) as i32 + (a.b == screen.b) as i32),
        );
        for y in (content.t - 2 * unit).max(0)..(content.b + 2 * unit).min(bounds.h()) {
            for x in (content.l - 2 * unit).max(0)..(content.r + 2 * unit).min(bounds.w()) {
                let p = &mut pixels[(y * bounds.w() + x) as usize];
                if content.contains(pt(x, y)) {
                    *p |= 0xff000000;
                }
                let dist = (edge.l - x)
                    .max(x - edge.r + 1)
                    .max(edge.t - y)
                    .max(y - edge.b + 1);
                if dist > 0 && dist <= unit {
                    *p = over(*p, 0x0f172a, 56 * (255 - opacity) / 255);
                } else if dist > unit && dist <= 2 * unit {
                    *p = over(*p, 0xffffff, 217 * (255 - opacity) / 255);
                }
                let active = (content.l - x)
                    .max(x - content.r + 1)
                    .max(content.t - y)
                    .max(y - content.b + 1)
                    + inset;
                if mode == Mode::Through {
                    let along = if y < content.t + inset || y >= content.b - inset {
                        x - content.l
                    } else {
                        y - content.t
                    };
                    if active > 0
                        && active <= (layout.dpi + 32) / 64
                        && along.rem_euclid(d(8)) < d(5)
                    {
                        *p = 0xffe11d74;
                    }
                } else if active > 0 && active <= unit {
                    *p = over(*p, possu_core::brand::BRAND, opacity);
                }
            }
        }
        marker(&mut frame, layout, content, opacity, mode);
        if opacity != 0 {
            badge(&mut frame, tag, layout.dpi, zoom, opacity, mode)?;
        }
        if mode == Mode::Through {
            for pixel in frame.pixels() {
                let scale = |v: u32| ((v & 255) * 199 + 127) / 255;
                *pixel = scale(*pixel)
                    | scale(*pixel >> 8) << 8
                    | scale(*pixel >> 16) << 16
                    | scale(*pixel >> 24) << 24;
            }
        }
        Some(Self {
            frame,
            bounds,
            content,
            badge: (opacity != 0).then_some(tag),
        })
    }
}

// CPUI accepts straight RGBA bytes. Keep the premultiplied compositing pass
// in-place and convert only once per changed frame.
impl Layer {
    fn rgba(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.frame.data.len() * 4);
        for &v in &self.frame.data {
            let [a, r, g, b] = v.to_be_bytes();
            let straight =
                |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            bytes.extend_from_slice(&match a {
                0 | 255 => [r, g, b, a],
                _ => [straight(r), straight(g), straight(b), a],
            });
        }
        bytes
    }
}
pub enum Action {
    Enable,
    Restore,
    Close,
}
pub trait Controls {
    /// Optional observer of the actual window frame before desktop composition.
    fn frame(&mut self, _frame: &mut cpui_render::Frame<'_>) {}
    fn toolbar_frame(&mut self, _frame: &mut cpui_render::Frame<'_>, _bounds: Area) {}
    fn focus(&mut self, active: bool);
    fn matches(&self, key: KeyCode, mods: ModifiersState) -> bool;
    fn menu(&self) -> Option<Action>;
    fn poll(&mut self) -> Option<Action>;
    fn through(&mut self, on: bool) -> bool;
    fn warning(&self, reason: &str);
}
struct View {
    window: Arc<Window>,
    renderer: Renderer,
    rgba: Vec<u8>,
    bounds: Area,
}
impl View {
    fn new(el: &ActiveEventLoop, a: Area, title: &str, cursor: CursorIcon) -> Result<Self, String> {
        let attrs = overlay::floating_attributes()
            .with_title(title)
            .with_transparent(false)
            .with_visible(false)
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(PhysicalPosition::new(a.l, a.t))
            .with_inner_size(PhysicalSize::new(a.w() as u32, a.h() as u32));
        let window = Arc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        window.set_cursor(cursor);
        let mut renderer = Renderer::new(window.clone(), Color::hex(0), &FontSet::default())
            .map_err(|e| e.to_string())?;
        renderer.set_transparent(true);
        Ok(Self {
            window,
            renderer,
            rgba: vec![],
            bounds: Area::default(),
        })
    }

    fn position(&mut self, a: Area) {
        if self.bounds != a {
            let pos = PhysicalPosition::new(a.l, a.t);
            if self.window.outer_position().ok() != Some(pos) {
                self.window.set_outer_position(pos);
            }
            let size = PhysicalSize::new(a.w() as u32, a.h() as u32);
            if self.window.inner_size() != size {
                let _ = self.window.request_inner_size(size);
            }
            self.bounds = a;
        }
    }
    fn present(&mut self, controls: &mut dyn Controls, toolbar: bool) {
        let a = self.bounds;
        self.renderer.resize();
        if !self.renderer.draw(|f| {
            f.pixels((0., 0.), a.w() as u32, a.h() as u32, &self.rgba, f.bounds());
            if toolbar {
                controls.toolbar_frame(f, a)
            } else {
                controls.frame(f);
            }
        }) {
            self.window.request_redraw();
        }
    }
}
struct Pin<'a> {
    controls: &'a mut dyn Controls,
    image: Image<'a>,
    layout: Layout,
    zoom: f64,
    opacity: u32,
    mode: Mode,
    view: Option<View>,
    toolbar: Option<View>,
    toolbar_mouse: Option<Point>,
    badge: Option<Area>,
    content: Area,
    mouse: Option<Point>,
    mods: ModifiersState,
    until: Instant,
    poll: Instant,
    error: Option<String>,
}
impl Pin<'_> {
    fn through_hit(&self, p: Point) -> bool {
        self.mode == Mode::Normal
            && self.badge.is_some_and(|b| {
                b.contains(p) && p.x >= b.l + self.layout.px(65) && p.x < b.l + self.layout.px(146)
            })
    }
    fn close_hit(&self, p: Point) -> bool {
        self.mode != Mode::Through
            && self
                .badge
                .is_some_and(|b| b.contains(p) && p.x >= b.r - self.layout.px(26))
    }
    fn window(&self) -> Arc<Window> {
        self.view.as_ref().unwrap().window.clone()
    }
    fn open(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let a = self.layout.image;
        let view = View::new(el, a, "Possu Pin", CursorIcon::Move)?;
        let window = view.window.clone();
        self.view = Some(view);
        self.refresh()?;
        overlay::show_floating(&window);
        window.focus_window();
        // Showing a previously hidden window can reset the compositor
        // state. Restore the bitmap now, even if no expose event follows.
        let view = self.view.as_mut().unwrap();
        view.renderer.window_changed();
        view.present(self.controls, false);
        window.request_redraw();
        Ok(())
    }
    fn refresh(&mut self) -> Result<(), String> {
        let layer = Layer::render(&self.image, self.layout, self.zoom, self.opacity, self.mode)
            .ok_or("无法分配贴图画布")?;
        self.badge = layer.badge;
        self.content = layer.content;
        let view = self.view.as_mut().unwrap();
        let a = layer.bounds;
        view.position(a);
        view.rgba = layer.rgba();
        // Keep only the image click-through. Move the existing badge pixels
        // into a separate hit-testable window without drawing them twice.
        if let Some(toolbar) = &mut self.toolbar {
            let b = layer.badge.ok_or("贴图操作条不可用")?;
            toolbar.position(self.layout.badge());
            toolbar.rgba.clear();
            for y in b.t..b.b {
                let start = ((y * a.w() + b.l) * 4) as usize;
                let row = &mut view.rgba[start..start + (b.w() * 4) as usize];
                toolbar.rgba.extend_from_slice(row);
                row.fill(0);
            }
            toolbar.present(self.controls, true);
        }
        view.present(self.controls, false);
        Ok(())
    }
    fn repaint(&mut self, el: &ActiveEventLoop) {
        if let Err(e) = self.refresh() {
            self.error = Some(e);
            el.exit();
        }
    }
    fn notice(&mut self) {
        self.until = Instant::now() + NOTICE;
        self.opacity = 255;
    }
    fn action(&mut self, el: &ActiveEventLoop, action: Action) {
        let w = self.window();
        match action {
            Action::Close => el.exit(),
            Action::Enable if self.mode != Mode::Through => {
                if !self.controls.through(true) {
                    self.controls.warning("鼠标穿透快捷键不可用，未开启穿透。");
                    return;
                }
                let Ok(toolbar) = View::new(
                    el,
                    self.layout.badge(),
                    "Possu Pin Controls",
                    CursorIcon::Pointer,
                ) else {
                    self.controls.through(false);
                    self.controls.warning("贴图操作条无法打开，未开启穿透。");
                    return;
                };
                if w.set_cursor_hittest(false).is_err() {
                    self.controls.through(false);
                    self.controls.warning("无法开启鼠标穿透。");
                    return;
                }
                // Let the desktop choose the next keyboard target. Showing
                // this non-activating window again preserves its topmost level.
                if w.has_focus() {
                    w.set_visible(false);
                    overlay::show_floating(&w);
                }
                self.toolbar = Some(toolbar);
                self.mode = Mode::Through;
                self.mouse = None;
                self.mods = ModifiersState::empty();
                self.notice();
                self.repaint(el);
                if !el.exiting()
                    && let Some(toolbar) = &mut self.toolbar
                {
                    overlay::show_floating(&toolbar.window);
                    toolbar.renderer.window_changed();
                    toolbar.window.request_redraw();
                }
            }
            Action::Restore if self.mode == Mode::Through => {
                if w.set_cursor_hittest(true).is_err() {
                    self.error = Some("无法恢复贴图交互".into());
                    el.exit();
                    return;
                }
                self.controls.through(false);
                self.toolbar_mouse = None;
                if let Some(toolbar) = self.toolbar.take() {
                    toolbar.window.set_visible(false);
                }
                self.mode = Mode::Restored;
                self.notice();
                self.repaint(el);
            }
            _ => {}
        }
    }
    fn update_layout(&mut self, el: &ActiveEventLoop, a: Area) {
        let displays: Vec<_> = el
            .available_monitors()
            .map(|m| {
                let p = m.position();
                let size = m.size();
                Display {
                    rect: area(p.x, p.y, size.width as i32, size.height as i32),
                    dpi: (96. * m.scale_factor()).round() as i32,
                }
            })
            .collect();
        let next = Layout::current(a, &displays);
        let prev = self.layout;
        self.layout = next;
        // Moving within one monitor normally translates the entire layer.
        // Rebuild only when clipping, the badge or a screen edge changes.
        let inside = |l: Layout| {
            l.image.l > l.screen.l
                && l.image.r < l.screen.r
                && l.image.t > l.screen.t
                && l.image.b < l.screen.b
        };
        if self.mode == Mode::Normal
            && self.opacity == 255
            && prev.dpi == next.dpi
            && inside(prev)
            && inside(next)
            && prev.image.w() == a.w()
            && prev.image.h() == a.h()
            && prev.marker() == next.marker()
            && local(prev.badge(), prev.image) == local(next.badge(), a)
        {
            let view = self.view.as_mut().unwrap();
            view.bounds = area(
                a.l - self.content.l,
                a.t - self.content.t,
                view.bounds.w(),
                view.bounds.h(),
            );
            self.notice();
            return;
        }
        self.notice();
        self.repaint(el);
    }
}
impl ApplicationHandler for Pin<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_none()
            && let Err(e) = self.open(el)
        {
            self.error = Some(e);
            el.exit();
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Destruction can be queued until the next run of the shared loop.
        // Hide both the image and its toolbar before returning to the caller.
        for view in [self.toolbar.take(), self.view.take()]
            .into_iter()
            .flatten()
        {
            view.window.set_visible(false);
            view.window.set_title("");
        }
        if self.mode == Mode::Through {
            self.controls.through(false);
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if el.exiting() || self.view.is_none() {
            return;
        }
        let now = Instant::now();
        if now >= self.poll {
            if let Some(action) = self.controls.poll() {
                self.action(el, action);
            }
            let mut fade = false;
            if self.mode == Mode::Restored && now >= self.until {
                self.mode = Mode::Normal;
                fade = true;
            }
            if self.mode == Mode::Normal
                && self.opacity != 0
                && (now >= self.until
                    || (!self.window().has_focus() && now + Duration::from_secs(2) >= self.until))
                && !self.mouse.is_some_and(|p| self.layout.badge().contains(p))
            {
                self.opacity = self.opacity.saturating_sub(85);
                fade = true;
            }
            if fade {
                self.repaint(el);
            }
            self.poll = now + Duration::from_millis(if self.opacity > 0 { 50 } else { 100 });
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.poll));
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if el.exiting() {
            return;
        }
        if let Some(toolbar) = &mut self.toolbar
            && toolbar.window.id() == id
        {
            match event {
                WindowEvent::CloseRequested => self.action(el, Action::Close),
                WindowEvent::Destroyed => self.action(el, Action::Restore),
                WindowEvent::RedrawRequested => toolbar.present(self.controls, true),
                WindowEvent::Resized(_) | WindowEvent::Occluded(false) => {
                    toolbar.renderer.window_changed();
                    toolbar.window.request_redraw();
                }
                WindowEvent::KeyboardInput { event, .. }
                    if event.state.is_pressed()
                        && !event.repeat
                        && event.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
                {
                    self.action(el, Action::Close)
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.toolbar_mouse = Some(pt(position.x as i32, position.y as i32))
                }
                WindowEvent::CursorLeft { .. } => self.toolbar_mouse = None,
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    state: ElementState::Pressed,
                    ..
                } => {
                    if let Some(p) = self.toolbar_mouse
                        && area(0, 0, toolbar.bounds.w(), toolbar.bounds.h()).contains(p)
                    {
                        let action = if p.x >= toolbar.bounds.w() - self.layout.px(26) {
                            Action::Close
                        } else {
                            Action::Restore
                        };
                        self.action(el, action);
                    }
                }
                _ => {}
            }
            return;
        }
        if self.view.as_ref().is_none_or(|v| v.window.id() != id) {
            return;
        }
        let w = self.window();
        let origin = self.view.as_ref().unwrap().bounds;
        let local_mouse = self.mouse.map(|p| pt(p.x - origin.l, p.y - origin.t));
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => el.exit(),
            WindowEvent::Resized(_) | WindowEvent::Occluded(false) => {
                self.view.as_mut().unwrap().renderer.window_changed();
                w.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.view.as_mut().unwrap().present(self.controls, false)
            }
            WindowEvent::Focused(on) => {
                self.controls.focus(on);
                if !on {
                    self.mods = ModifiersState::empty();
                }
            }
            WindowEvent::Moved(pos) => {
                if let Ok(actual) = w.outer_position()
                    && actual == pos
                    && (pos.x, pos.y) != (origin.l, origin.t)
                {
                    let c = self.content;
                    self.update_layout(el, area(pos.x + c.l, pos.y + c.t, c.w(), c.h()));
                }
            }
            WindowEvent::ScaleFactorChanged {
                mut inner_size_writer,
                ..
            } => {
                let _ = inner_size_writer
                    .request_inner_size(PhysicalSize::new(origin.w() as u32, origin.h() as u32));
                self.update_layout(el, self.layout.image);
            }
            // A pin may regain keyboard focus through the task switcher.
            // Esc must still close it without intercepting other apps' keys.
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && !event.repeat
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape) =>
            {
                el.exit()
            }
            _ if self.mode == Mode::Through => {}
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !event.repeat =>
            {
                if let PhysicalKey::Code(key) = event.physical_key
                    && self.controls.matches(key, self.mods)
                {
                    self.action(el, Action::Enable)
                }
            }
            WindowEvent::CursorLeft { .. } => self.mouse = None,
            WindowEvent::CursorMoved { position, .. } => {
                let p = pt(position.x as i32, position.y as i32);
                let screen = pt(origin.l + p.x, origin.t + p.y);
                if self.mouse.replace(screen) == Some(screen) {
                    return;
                }
                w.set_cursor(if self.through_hit(p) || self.close_hit(p) {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Move
                });
                // Never extend the restored notice on pointer movement.
                let changed = self.opacity != 255 || self.mode == Mode::Restored;
                self.mode = Mode::Normal;
                self.notice();
                if changed {
                    self.repaint(el);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state: ElementState::Released,
                ..
            } => {
                if let Some(action) = self.controls.menu() {
                    self.action(el, action);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                if let Some(p) = local_mouse {
                    if self.close_hit(p) {
                        el.exit()
                    } else if self.through_hit(p) {
                        self.action(el, Action::Enable)
                    } else {
                        let _ = w.drag_window();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if d != 0.
                    && let Some(p) = self.mouse
                {
                    let z = (self.zoom * if d > 0. { 1.1 } else { 1. / 1.1 }).clamp(0.1, 5.);
                    let scale = |v: i32| ((v as f64 * z).round() as i32).clamp(1, 32000);
                    let a = self
                        .layout
                        .zoom(p, scale(self.image.w), scale(self.image.h));
                    self.zoom = z;
                    self.update_layout(el, a);
                }
            }
            _ => {}
        }
    }
}

pub fn run(
    pixels: &[u32],
    rect: Area,
    displays: &[Display],
    controls: &mut dyn Controls,
    configure: impl FnOnce(&mut overlay::EventLoopBuilder<()>),
) -> Result<(), String> {
    let image = Image {
        pixels,
        w: rect.w(),
        h: rect.h(),
    };
    let mut pin = Pin {
        image,
        layout: Layout::current(rect, displays),
        zoom: 1.,
        mode: Mode::Normal,
        opacity: 255,
        view: None,
        toolbar: None,
        toolbar_mouse: None,
        badge: None,
        content: Area::default(),
        mouse: None,
        mods: ModifiersState::empty(),
        controls,
        error: None,
        until: Instant::now() + NOTICE,
        poll: Instant::now(),
    };
    overlay::run_app(&mut pin, configure)?;
    pin.error.map_or(Ok(()), Err)
}
#[cfg(test)]
#[test]
fn pin_edges_and_zoom() {
    for dpi in [96, 120, 144, 192] {
        let screen = area(-1920, 0, 1920, 1080);
        for image in [
            screen,
            area(-1920, 0, 4, 4),
            area(-20, 5, 20, 100),
            area(-1500, 400, 500, 200),
        ] {
            let l = Layout { image, screen, dpi };
            let b = l.badge();
            assert!(b.l >= screen.l && b.r <= screen.r && b.t >= screen.t && b.b <= screen.b);
            let p = pt(image.l + image.w() / 2, image.t + image.h() / 2);
            let z = l.zoom(p, image.w() * 2, image.h() * 2);
            assert_eq!(p, pt(z.l + z.w() / 2, z.t + z.h() / 2));
        }
    }
}

#[cfg(test)]
#[test]
fn idle_pin_on_dark_and_fullscreen() {
    let image = Image {
        pixels: &vec![0x121212; 300 * 160],
        w: 300,
        h: 160,
    };
    for dpi in [96, 120, 144, 192] {
        let a = area(50, 100, image.w, image.h);
        for screen in [area(0, 0, 800, 600), a] {
            let layout = Layout {
                image: a,
                screen,
                dpi,
            };
            let mut layer = Layer::render(&image, layout, 1., 0, Mode::Normal).unwrap();
            let c = layer.content;
            let w = layer.frame.w;
            let pixels = layer.frame.pixels();
            // Only the corner marker may cover the image interior.
            let (marker, _) = layout.marker();
            let margin = if screen == a { layout.px(1) } else { 0 };
            let mut marked = false;
            for y in margin..c.h() - margin {
                for x in margin..c.w() - margin {
                    let pixel = pixels[((c.t + y) * w + c.l + x) as usize];
                    if marker.contains(pt(x, y)) {
                        marked |= pixel != 0xff121212;
                    } else {
                        assert_eq!(pixel, 0xff121212, "({x},{y}) at {dpi} DPI");
                    }
                }
            }
            assert!(marked);
            if screen != a {
                let x = c.l - layout.px(1) - 1;
                let light = pixels[((c.t + 40) * w + x) as usize];
                assert!(light & 255 > 190);
            }
            assert_ne!(pixels[(c.t * w + c.l) as usize], 0xff121212);
        }
    }
}

#[test]
fn large_zoom_clips_before_allocation() {
    let image = Image {
        pixels: &[0x112233; 16],
        w: 4,
        h: 4,
    };
    let layout = Layout {
        image: area(-12000, -14000, 32000, 32000),
        screen: area(-1920, 0, 1920, 1080),
        dpi: 96,
    };
    let layer = Layer::render(&image, layout, 5., 255, Mode::Through).unwrap();
    assert!(layer.frame.w <= 2016 && layer.frame.h <= 1176);
    assert_eq!(
        layer.frame.data[500 * layer.frame.w as usize + 500] >> 24,
        199
    );
    assert!(image.pixels.iter().all(|&v| v == 0x112233));
}

#[test]
fn pin_marker_avoids_edges_and_tracks_dpi_not_zoom() {
    for dpi in [96, 120, 144, 192, 288] {
        let screen = area(-1920, -400, 1920, 1080);
        let base = Layout {
            image: area(-1500, -200, 600, 400),
            screen,
            dpi,
        };
        let d = |x| base.px(x);
        let (corner, inset) = base.marker();
        assert!(!inset);
        assert_eq!(corner, area(-d(11), -d(11), d(22), d(22)));
        assert!((corner.l + corner.r).abs() <= 1 && (corner.t + corner.b).abs() <= 1);
        for image in [area(-1500, -200, 60, 40), area(-1500, -200, 3000, 2000)] {
            assert_eq!(Layout { image, ..base }.marker().0, corner);
        }
        for image in [
            area(-1920, 0, 90, 80),
            area(-800, -400, 240, 100),
            area(-1930, -410, 50, 60),
            screen,
        ] {
            let (a, inside) = Layout { image, ..base }.marker();
            assert!(inside && image.l + a.l >= screen.l && image.t + a.t >= screen.t);
            assert_eq!(a.w(), d(22));
        }
    }
}

#[test]
fn pin_marker_yields_to_small_toolbar_and_preserves_content() {
    let layout = Layout {
        image: area(100, 100, 80, 80),
        screen: area(0, 0, 800, 600),
        dpi: 96,
    };
    let mut frame = Surface::new(200, 200).unwrap();
    let content = area(60, 60, 80, 80);
    for y in content.t..content.b {
        frame.data[(y * 200 + 60) as usize..(y * 200 + 140) as usize].fill(0xff121212);
    }
    let before = frame.data.clone();
    marker(&mut frame, layout, content, 255, Mode::Normal);
    assert!(frame.data == before);
    marker(&mut frame, layout, content, 0, Mode::Normal);
    assert!(
        frame
            .data
            .contains(&(0xff000000 | possu_core::brand::BRAND))
    );
    assert!(frame.data.contains(&0xff1e293b));
    assert_ne!(frame.data[60 * 200 + 60], before[60 * 200 + 60]);
    for (i, pixel) in frame.data.iter().enumerate() {
        let p = pt(i as i32 % 200, i as i32 / 200);
        if content.contains(p) && (p.x >= content.l + 11 || p.y >= content.t + 11) {
            assert_eq!(*pixel, before[i]);
        }
    }
}
