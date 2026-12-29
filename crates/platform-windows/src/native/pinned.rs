//! Display-only pin chrome. The captured DIB stays untouched at every zoom.
use super::*;
use crate::{
    pin_shortcut::{self, Shortcut},
    pins,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Normal,
    Through,
    Restored,
}

use std::time::{Duration, Instant};
use zeno::PathBuilder;

const BLEND: BLENDFUNCTION = BLENDFUNCTION {
    BlendOp: AC_SRC_OVER as u8,
    BlendFlags: 0,
    SourceConstantAlpha: 255,
    AlphaFormat: AC_SRC_ALPHA as u8,
};
const NOTICE: Duration = Duration::from_millis(2500);

fn coords(l: LPARAM) -> Point {
    pt(l as i16 as i32, (l >> 16) as i16 as i32)
}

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
    unsafe fn current(image: Area) -> Self {
        let monitor = MonitorFromRect(
            &RECT {
                left: image.l,
                top: image.t,
                right: image.r,
                bottom: image.b,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        let r = info.rcMonitor;
        let mut x = 96;
        let mut y = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        Self {
            image,
            screen: area(r.left, r.top, r.right - r.left, r.bottom - r.top),
            dpi: (x as i32).clamp(96, 768),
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

// Source-over with premultiplied BGRA, as required by UpdateLayeredWindow.
fn over(bg: u32, color: u32, alpha: u32) -> u32 {
    let a = alpha + ((bg >> 24) * (255 - alpha) + 127) / 255;
    (a << 24) | draw::blend(bg, color, alpha)
}

unsafe fn badge(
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
        area(d(2), d(2), a.w() - d(4), a.h() - d(4))
    };
    draw::shape(tile.dc, button, d(4), 0xff7eb6, d(1), Some(0xffeaf2));
    let label = match mode {
        Mode::Normal => "鼠标穿透",
        Mode::Through => "穿透中 · 鼠标直达下层",
        Mode::Restored => "已恢复贴图交互",
    };
    if mode == Mode::Normal {
        draw::shape(
            tile.dc,
            area(d(72), d(5), d(10), d(14)),
            d(5),
            0xe11d74,
            d(1),
            None,
        );
        draw::shape(
            tile.dc,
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
    draw::label(&mut tile, text, label, d(11), 0xe11d74);
    if mode == Mode::Normal {
        let icon = "M9.8 2.2L13.8 6.2L12.4 7.6L11.2 7.2L8.6 9.8L9.2 12.2L7.8 13.6L5.4 11.2L2.4 14.2L1.8 13.6L4.8 10.6L2.4 8.2L3.8 6.8L6.2 7.4L8.8 4.8L8.4 3.6Z";
        let scale = d(12) as f32 / 16.;
        let (mask, pos) = zeno::Mask::new(icon)
            .transform(Some(zeno::Transform::scale(scale, scale)))
            .render();
        let icon_pixels = tile.pixels();
        for (i, v) in mask.iter().enumerate() {
            let x = d(9) + pos.left + i as i32 % pos.width as i32;
            let y = d(6) + pos.top + i as i32 / pos.width as i32;
            icon_pixels[(y * a.w() + x) as usize] =
                draw::blend(0x1e293b, possu_core::brand::CAPTURE_ON_DARK, *v as u32);
        }
        draw::label(
            &mut tile,
            area(d(25), -d(1), d(32), a.h()),
            &format!("{:.0}%", zoom * 100.),
            d(11),
            0xf8fafc,
        );
        draw::shape(
            tile.dc,
            area(d(61), d(7), d(1), d(10)),
            0,
            0x485569,
            1,
            Some(0x485569),
        );
        draw::label(
            &mut tile,
            area(d(153), -d(1), d(14), a.h()),
            "×",
            d(12),
            0xcbd5e1,
        );
    }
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

struct Layer {
    frame: Surface,
    bounds: Area,
    content: Area,
    badge: Option<Area>,
}
impl Layer {
    unsafe fn render(
        image: &mut Surface,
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
        let bounds = area(left, top, right - left, bottom - top);
        // Avoid allocating a giant desktop-sized DIB at high wheel zoom.
        if bounds.w() as i64 * bounds.h() as i64 > 32_000_000 {
            return None;
        }
        let mut frame = Surface::new(bounds.w(), bounds.h())?;
        let content = local(a, bounds);
        let tag = local(b, bounds);
        frame.pixels().fill(0);
        let strength = 0.6 + 0.4 * opacity as f32 / 255.;
        shadow(&mut frame, content, content, d(12), d(16), 36. * strength);
        shadow(&mut frame, content, content, d(2), d(4), 20. * strength);
        if opacity != 0 {
            shadow(&mut frame, tag, content, d(4), d(6), 0.18 * opacity as f32);
        }
        if a.w() == image.w && a.h() == image.h {
            if !frame.copy(image, area(0, 0, image.w, image.h), content.l, content.t) {
                return None;
            }
        } else {
            SetStretchBltMode(frame.dc, HALFTONE);
            if StretchBlt(
                frame.dc,
                content.l,
                content.t,
                a.w(),
                a.h(),
                image.dc,
                0,
                0,
                image.w,
                image.h,
                SRCCOPY,
            ) == 0
            {
                return None;
            }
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
        for y in content.t - 2 * unit..content.b + 2 * unit {
            for x in content.l - 2 * unit..content.r + 2 * unit {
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

    unsafe fn show(&self, hwnd: HWND) -> bool {
        let dst = POINT {
            x: self.bounds.l,
            y: self.bounds.t,
        };
        let size = SIZE {
            cx: self.frame.w,
            cy: self.frame.h,
        };
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            &dst,
            &size,
            self.frame.dc,
            &POINT::default(),
            0,
            &BLEND,
            ULW_ALPHA,
        ) != 0
    }
}

// Only the pin installs a Layer pointer, and only while its owned Box is live.
pub(super) unsafe fn message(hwnd: HWND, msg: u32, _w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let layer = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Layer).as_ref()?;
    match msg {
        WM_NCHITTEST => {
            let mut p = POINT {
                x: coords(l).x,
                y: coords(l).y,
            };
            ScreenToClient(hwnd, &mut p);
            let point = pt(p.x, p.y);
            if layer.content.contains(point) || layer.badge.is_some_and(|a| a.contains(point)) {
                Some(HTCLIENT as _)
            } else {
                Some(HTTRANSPARENT as _)
            }
        }
        WM_PRINTCLIENT => Some(AlphaBlend(
            _w as HDC,
            0,
            0,
            layer.frame.w,
            layer.frame.h,
            layer.frame.dc,
            0,
            0,
            layer.frame.w,
            layer.frame.h,
            BLEND,
        ) as _),
        _ => None,
    }
}

// HTTRANSPARENT alone only continues hit testing within the same thread.
// Layered windows can delegate hit testing to Windows across processes.
unsafe fn set_passthrough(hwnd: HWND, enabled: bool) -> bool {
    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if enabled && style & WS_EX_LAYERED as isize == 0 {
        return false;
    }
    let mask = (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as isize;
    let next = if enabled { style | mask } else { style & !mask };
    style == next || SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) != 0
}

struct Pin {
    image: Surface,
    layout: Layout,
    zoom: f64,
    opacity: u32,
    layer: Option<Box<Layer>>,
    mode: Mode,
}
impl Pin {
    unsafe fn refresh(&mut self, hwnd: HWND) {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        self.layer = None;
        if let Some(layer) = Layer::render(
            &mut self.image,
            self.layout,
            self.zoom,
            self.opacity,
            self.mode,
        ) {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
            if layer.show(hwnd) {
                let layer = Box::new(layer);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&*layer as *const Layer) as isize);
                self.layer = Some(layer);
                return;
            }
        }
        // GDI can still draw a very large zoom without an intermediate bitmap.
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED as isize));
        let a = self.layout.image;
        SetWindowPos(hwnd, HWND_TOPMOST, a.l, a.t, a.w(), a.h(), SWP_SHOWWINDOW);
        self.fallback(hwnd);
    }
    unsafe fn fallback(&self, hwnd: HWND) {
        let a = self.layout.image;
        present(hwnd, &self.image, a.w(), a.h());
        let dc = GetDC(hwnd);
        if !dc.is_null() {
            let u = self.layout.px(1);
            draw::shape(
                dc,
                area(u / 2, u / 2, a.w() - u / 2, a.h() - u / 2),
                0,
                possu_core::brand::BRAND,
                u,
                None,
            );
            ReleaseDC(hwnd, dc);
        }
    }
    unsafe fn moved(&mut self, hwnd: HWND) {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let a = self.layout.image;
        let (x, y) = self
            .layer
            .as_ref()
            .map_or((0, 0), |l| (l.content.l, l.content.t));
        self.layout = Layout::current(area(rect.left + x, rect.top + y, a.w(), a.h()));
    }
    fn through_hit(&self, p: Point) -> bool {
        self.mode == Mode::Normal
            && self.layer.as_ref().and_then(|l| l.badge).is_some_and(|b| {
                b.contains(p) && p.x >= b.l + self.layout.px(65) && p.x < b.l + self.layout.px(146)
            })
    }
    fn close_hit(&self, p: Point) -> bool {
        self.mode == Mode::Normal
            && self
                .layer
                .as_ref()
                .and_then(|l| l.badge)
                .is_some_and(|b| b.contains(p) && p.x >= b.r - self.layout.px(26))
    }
}

const HOTKEY: i32 = 99;
const TIMER: usize = 2;
const RETRY: usize = 3;

// One pin owns the shared shortcut. Other processes monitor its window
// so they can take over even if the owner exits without a clean shutdown.
const KEY_OWNER: *const u16 = windows_sys::w!("Possu.Pin.RestoreKey");
unsafe fn has_owner() -> bool {
    pins::windows()
        .iter()
        .any(|&p| !GetPropW(p, KEY_OWNER).is_null())
}

unsafe fn register_restore(hwnd: HWND, key: &Shortcut) -> bool {
    if RegisterHotKey(hwnd, HOTKEY, key.mods | MOD_NOREPEAT, key.vk as u32) == 0 {
        return false;
    }
    if SetPropW(hwnd, KEY_OWNER, hwnd) == 0 {
        UnregisterHotKey(hwnd, HOTKEY);
        return false;
    }
    true
}

unsafe fn claim_restore(hwnd: HWND, key: &Shortcut) -> bool {
    register_restore(hwnd, key) || (has_owner() && SetTimer(hwnd, RETRY, 500, None) != 0)
}

unsafe fn context(hwnd: HWND, key: &Shortcut) -> u32 {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return 0;
    }
    AppendMenuW(
        menu,
        MF_STRING,
        1,
        wide(&format!("鼠标穿透\t{}", key.label)).as_ptr(),
    );
    AppendMenuW(menu, MF_STRING, 2, windows_sys::w!("关闭贴图\tEsc"));
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    id as u32
}

unsafe fn release_key(hwnd: HWND) {
    KillTimer(hwnd, RETRY);
    UnregisterHotKey(hwnd, HOTKEY);
    RemovePropW(hwnd, KEY_OWNER);
}

impl Pin {
    unsafe fn enable(&mut self, hwnd: HWND, key: &Shortcut) -> Result<(), &'static str> {
        if self.layer.is_none() {
            return Err("贴图过大，请缩小后再开启穿透。");
        }
        if !claim_restore(hwnd, key) {
            return Err("鼠标穿透快捷键不可用，未开启穿透。");
        }
        self.mode = Mode::Through;
        self.opacity = 255;
        self.refresh(hwnd);
        if !set_passthrough(hwnd, true) {
            release_key(hwnd);
            self.mode = Mode::Normal;
            self.refresh(hwnd);
            return Err("无法开启鼠标穿透。");
        }
        KillTimer(hwnd, TIMER);
        if GetForegroundWindow() == hwnd {
            let others = pins::windows();
            let mut next = GetWindow(hwnd, GW_HWNDNEXT);
            while !next.is_null() {
                if !others.contains(&next)
                    && IsIconic(next) == 0
                    && IsWindowVisible(next) != 0
                    && IsWindowEnabled(next) != 0
                    && GetWindowLongPtrW(next, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize == 0
                    && SetForegroundWindow(next) != 0
                {
                    break;
                }
                next = GetWindow(next, GW_HWNDNEXT);
            }
        }
        Ok(())
    }

    unsafe fn restore(&mut self, hwnd: HWND) {
        if !set_passthrough(hwnd, false) {
            return;
        }
        release_key(hwnd);
        self.mode = Mode::Restored;
        self.refresh(hwnd);
        SetTimer(hwnd, TIMER, 50, None);
    }
}

pub(super) unsafe fn pin(hwnd: HWND, image: Surface, origin: Point) {
    let layout = Layout::current(area(origin.x, origin.y, image.w, image.h));
    let mut pin = Pin {
        layout,
        image,
        zoom: 1.,
        opacity: 255,
        layer: None,
        mode: Mode::Normal,
    };
    SetClassLongPtrW(
        hwnd,
        GCLP_HCURSOR,
        LoadCursorW(null_mut(), IDC_SIZEALL) as _,
    );
    SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
    pin.refresh(hwnd);
    let mut until = Instant::now() + NOTICE;
    SetPropW(
        hwnd,
        windows_sys::w!("Possu.Pin.Width"),
        pin.image.w as usize as _,
    );
    SetPropW(
        hwnd,
        windows_sys::w!("Possu.Pin.Height"),
        pin.image.h as usize as _,
    );
    SetTimer(hwnd, TIMER, 50, None);
    let mut key = Shortcut::load();
    let mut last_cursor = None;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == pin_shortcut::RELOAD {
            let updated = Shortcut::load();
            if key != updated {
                key = updated;
                if pin.mode == Mode::Through && !GetPropW(hwnd, KEY_OWNER).is_null() {
                    release_key(hwnd);
                    if !claim_restore(hwnd, &key) {
                        pin.restore(hwnd);
                        until = Instant::now() + NOTICE;
                    }
                }
            }
            continue;
        }
        if msg.message == WM_HOTKEY && msg.wParam == HOTKEY as usize {
            let pins = pins::windows();
            let focused = GetForegroundWindow();
            if !focused.is_null()
                && (focused == FindWindowW(CLASS, CAPTURE_TITLE)
                    || (pins.contains(&focused) && !pins::active(focused)))
            {
                PostMessageW(focused, pins::ENABLE, 0, 0);
            } else {
                pins::restore(&pins);
            }
            continue;
        }
        if pin.mode == Mode::Through {
            match msg.message {
                pins::RESTORE => {
                    pin.restore(hwnd);
                    until = Instant::now() + NOTICE;
                }
                WM_TIMER if msg.wParam == RETRY => {
                    if has_owner() {
                        continue;
                    }
                    // A settings notification may still be queued during owner handoff.
                    key = Shortcut::load();
                    if register_restore(hwnd, &key) {
                        KillTimer(hwnd, RETRY);
                    } else if !has_owner() {
                        pin.restore(hwnd);
                        until = Instant::now() + NOTICE;
                    }
                }
                WM_MOUSEFIRST..=WM_MOUSELAST | WM_KEYFIRST..=WM_KEYLAST => {}
                _ => {
                    DispatchMessageW(&msg);
                }
            }
            continue;
        }
        let enable = match msg.message {
            WM_RBUTTONUP => match context(hwnd, &key) {
                1 => true,
                2 => break,
                _ => continue,
            },
            WM_LBUTTONDOWN => pin.through_hit(coords(msg.lParam)),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                key.matches(msg.wParam as u16) && msg.lParam & (1 << 30) == 0
            }
            pins::ENABLE => true,
            _ => false,
        };
        if enable {
            if let Err(reason) = pin.enable(hwnd, &key) {
                alert(hwnd, reason);
            }
            continue;
        }
        match msg.message {
            WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => break,
            WM_LBUTTONDOWN => {
                if pin.close_hit(coords(msg.lParam)) {
                    break;
                }
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as _, msg.lParam);
                pin.moved(hwnd);
                until = Instant::now() + NOTICE;
                SetTimer(hwnd, TIMER, 50, None);
                pin.opacity = 255;
                pin.refresh(hwnd);
            }
            WM_MOUSEWHEEL => {
                let factor = if (msg.wParam as i32) >> 16 > 0 {
                    1.1
                } else {
                    1. / 1.1
                };
                pin.zoom = (pin.zoom * factor).clamp(0.1, 5.);
                let scale = |v: i32| ((v as f64 * pin.zoom).round() as i32).clamp(1, 32000);
                let next =
                    pin.layout
                        .zoom(coords(msg.lParam), scale(pin.image.w), scale(pin.image.h));
                pin.layout = Layout::current(next);
                SetTimer(hwnd, TIMER, 50, None);
                pin.opacity = 255;
                until = Instant::now() + NOTICE;
                pin.refresh(hwnd);
            }
            WM_MOUSEMOVE => {
                // Window updates can synthesize a move under a stationary pointer.
                let point = pt(msg.pt.x, msg.pt.y);
                if last_cursor.replace(point) == Some(point) {
                    continue;
                }

                let cursor =
                    if pin.close_hit(coords(msg.lParam)) || pin.through_hit(coords(msg.lParam)) {
                        IDC_HAND
                    } else {
                        IDC_SIZEALL
                    };
                SetCursor(LoadCursorW(null_mut(), cursor));
                until = Instant::now() + NOTICE;
                if pin.opacity != 255 {
                    SetTimer(hwnd, TIMER, 50, None);
                    pin.opacity = 255;
                    pin.refresh(hwnd);
                }
            }
            WM_TIMER if msg.wParam == TIMER => {
                if pin.mode == Mode::Restored {
                    if Instant::now() < until {
                        continue;
                    }
                    pin.mode = Mode::Normal;
                    pin.refresh(hwnd);
                }
                if pin.opacity == 0 || pin.layer.is_none() {
                    KillTimer(hwnd, TIMER);
                    continue;
                }
                if Instant::now() >= until || GetForegroundWindow() != hwnd {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&mut cursor) != 0
                        && pin.layout.badge().contains(pt(cursor.x, cursor.y))
                    {
                        continue;
                    }
                    pin.opacity = pin.opacity.saturating_sub(85);
                    pin.refresh(hwnd);
                }
            }
            WM_PAINT => {
                if pin.layer.is_some() {
                    ValidateRect(hwnd, null());
                } else {
                    pin.fallback(hwnd);
                }
            }
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    release_key(hwnd);
    KillTimer(hwnd, TIMER);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
}

#[cfg(test)]
pub(super) unsafe fn check_pin(hwnd: HWND, image: Surface) {
    let layout = Layout {
        image: area(560, 452, 1680, 1040),
        screen: area(0, 0, 2560, 2048),
        dpi: 192,
    };
    let mut pin = Pin {
        image,
        layout,
        zoom: 1.,
        opacity: 255,
        layer: None,
        mode: Mode::Normal,
    };
    for (opacity, name, mode) in [
        (255, "client", Mode::Normal),
        (0, "idle", Mode::Normal),
        (255, "through", Mode::Through),
        (255, "restored", Mode::Restored),
    ] {
        pin.mode = mode;
        pin.opacity = opacity;
        pin.refresh(hwnd);
        let layer = pin.layer.as_ref().unwrap();
        let mut rect = RECT::default();
        assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
        assert_eq!(
            (rect.left + layer.content.l, rect.top + layer.content.t),
            (560, 452)
        );
        let mut desktop = Surface::new(2560, 2048).unwrap();
        desktop.pixels().fill(0xffffff);
        SetViewportOrgEx(desktop.dc, rect.left, rect.top, null_mut());
        assert_ne!(
            SendMessageW(
                hwnd,
                WM_PRINTCLIENT,
                desktop.dc as usize,
                PRF_CLIENT as isize
            ),
            0
        );
        SetViewportOrgEx(desktop.dc, 0, 0, null_mut());
        desktop
            .encode(std::fs::File::create(format!("../../target/capture-pin-{name}.png")).unwrap())
            .unwrap();
        let rgb = |x: usize, y: usize| y * 2560 + x;
        let pixels = desktop.pixels();
        if mode != Mode::Normal {
            let b = layer.badge.unwrap();
            assert!(!pin.through_hit(pt(b.l + 200, b.t + 20)));
            assert!(!pin.close_hit(pt(b.r - 30, b.t + 20)));
            let layer = pin.layer.as_mut().unwrap();
            let i = ((layer.content.t + 80) * layer.frame.w + layer.content.l + 80) as usize;
            assert_eq!(
                layer.frame.pixels()[i] >> 24,
                if mode == Mode::Through { 199 } else { 255 }
            );
            continue;
        }
        assert_eq!(pixels[rgb(562, 454)] & 0xffffff, 0xffffff);
        let edge = pixels[rgb(559, 700)] & 0xffffff;
        if opacity == 255 {
            assert_eq!(pixels[rgb(560, 700)] & 0xffffff, possu_core::brand::BRAND);
            let b = layer.badge.unwrap();
            assert!(pin.through_hit(pt(b.l + 200, b.t + 20)));
            assert!(pin.close_hit(pt(b.r - 30, b.t + 24)));
            assert!(!pin.close_hit(pt(b.l + 16, b.t + 24)));
        } else {
            assert!(layer.badge.is_none());
            assert_eq!(pixels[rgb(560, 452)] & 0xffffff, 0xffffff);
            assert!(edge < 0xd0d0d0);
        }
        assert!(pin.image.pixels().iter().all(|&p| p == 0xffffff));
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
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
    let mut image = Surface::new(300, 160).unwrap();
    image.pixels().fill(0x121212);
    for dpi in [96, 120, 144, 192] {
        let a = area(50, 100, image.w, image.h);
        for screen in [area(0, 0, 800, 600), a] {
            let layout = Layout {
                image: a,
                screen,
                dpi,
            };
            let mut layer =
                unsafe { Layer::render(&mut image, layout, 1., 0, Mode::Normal).unwrap() };
            let c = layer.content;
            let w = layer.frame.w;
            let pixels = layer.frame.pixels();
            assert_eq!(pixels[((c.t + 40) * w + c.l + 40) as usize], 0xff121212);
            if screen != a {
                let x = c.l - layout.px(1) - 1;
                let light = pixels[((c.t + 40) * w + x) as usize];
                assert!(light & 255 > 190);
                assert_eq!(pixels[(c.t * w + c.l) as usize], 0xff121212);
            } else {
                assert_ne!(pixels[(c.t * w + c.l) as usize], 0xff121212);
            }
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "opens a pin above a synthetic Windows target"]
fn pin_passthrough() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let backing = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP | WS_VISIBLE | 6 | 256, // SS_WHITERECT | SS_NOTIFY
            100,
            100,
            400,
            300,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!backing.is_null());
        let mut editor = tests::sample();
        let hwnd = window(&mut editor).unwrap();
        assert!(!set_passthrough(hwnd, true));
        let mut image = Surface::new(300, 180).unwrap();
        image.pixels().fill(0xffffff);
        let mut pin = Pin {
            image,
            layout: Layout::current(area(150, 160, 300, 180)),
            zoom: 1.,
            opacity: 255,
            layer: None,
            mode: Mode::Normal,
        };
        pin.refresh(hwnd);
        let original = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let hit = || {
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
            WindowFromPoint(POINT { x: 270, y: 220 })
        };
        assert_eq!(hit(), hwnd);
        for _ in 0..2 {
            assert!(set_passthrough(hwnd, true));
            assert_eq!(hit(), backing);
            assert!(set_passthrough(hwnd, false));
            assert_eq!(hit(), hwnd);
            assert_eq!(GetWindowLongPtrW(hwnd, GWL_EXSTYLE), original);
        }
        SetWindowTextW(hwnd, windows_sys::w!("Possu Pin"));
        let second = window(&mut editor).unwrap();
        SetWindowTextW(second, windows_sys::w!("Possu Pin"));
        let mut other = Pin {
            image: Surface::new(100, 100).unwrap(),
            layout: Layout::current(area(340, 160, 100, 100)),
            zoom: 1.,
            opacity: 255,
            layer: None,
            mode: Mode::Normal,
        };
        other.refresh(second);
        let key = Shortcut::from_preferences("key=8|Ctrl+Alt+F9");
        assert_ne!(RegisterHotKey(second, 101, key.mods, key.vk.into()), 0);
        assert!(pin_shortcut::check(&key.label, true).is_err());
        assert!(pin.enable(hwnd, &key).is_err());
        assert!(!pins::active(hwnd));
        UnregisterHotKey(second, 101);
        assert!(pin_shortcut::check(&key.label, true).is_ok());
        pin.enable(hwnd, &key).unwrap();
        assert!(has_owner());
        assert_eq!(hit(), backing);
        assert!(!pins::active(second));
        other.enable(second, &key).unwrap();
        let windows = pins::windows();
        assert!(windows.contains(&hwnd) && windows.contains(&second));
        pins::restore(&[hwnd]);
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&mut msg, hwnd, pins::RESTORE, pins::RESTORE, PM_REMOVE),
            0
        );
        pin.restore(hwnd);
        assert!(!pins::active(hwnd) && pins::active(second));
        assert!(!has_owner());
        assert!(register_restore(second, &key));
        pins::restore(&[hwnd, second]);
        assert_ne!(
            PeekMessageW(&mut msg, second, pins::RESTORE, pins::RESTORE, PM_REMOVE),
            0
        );
        other.restore(second);
        assert!(!pins::active(second));
        assert_eq!(hit(), hwnd);
        DestroyWindow(second);
        DestroyWindow(hwnd);
        DestroyWindow(backing);
    }
}
