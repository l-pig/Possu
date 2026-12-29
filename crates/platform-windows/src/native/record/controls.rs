use super::*;
use possu_capture::raster;
use possu_core::brand::{BRAND, CAPTURE_FOCUS};

fn position(a: Area, s: Area, d: impl Fn(i32) -> i32) -> (Area, bool) {
    let (w, h, gap) = (d(452), d(32), d(8));
    let x = (a.l + (a.w() - w) / 2).clamp(s.l, (s.r - w).max(s.l));
    let y = (a.t + (a.h() - h) / 2).clamp(s.t, (s.b - h).max(s.t));
    let (x, y, overlap) = if a.t - s.t >= d(48) {
        (x, a.t - gap - h, false)
    } else if s.b - a.b >= gap + h {
        (x, a.b + gap, false)
    } else if s.r - a.r >= w + gap {
        (a.r + gap, y, false)
    } else if a.l - s.l >= w + gap {
        (a.l - gap - w, y, false)
    } else {
        (x, s.t + gap, true)
    };
    (area(x, y, w, h), overlap)
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = CreateSolidBrush(CAPTURE_FOCUS.swap_bytes() >> 8);
            FillRect(dc, &paint.rcPaint, brush);
            DeleteObject(brush);
            EndPaint(hwnd, &paint);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

pub(super) struct Controls {
    pub hwnd: HWND,
    border: HWND,
    frame: Surface,
    buttons: [Area; 3],
    size: (i32, i32),
    dpi: i32,
    last: Option<(u64, bool)>,
}
impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                KillTimer(self.hwnd, TIMER);
                DestroyWindow(self.hwnd);
            }
            if !self.border.is_null() {
                DestroyWindow(self.border);
            }
        }
    }
}

impl Controls {
    pub unsafe fn new(e: &Editor) -> Result<Self, String> {
        let a = e.state.sel;
        let d = |v| e.state.px(v);
        let (bar, overlap) = position(a, e.monitor(), d);
        let instance = GetModuleHandleW(null());
        let class = windows_sys::w!("PossuRecordControls");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let make = |r: Area, flags| {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | flags,
                class,
                windows_sys::w!("Possu 录屏"),
                WS_POPUP,
                e.origin.x + r.l,
                e.origin.y + r.t,
                r.w(),
                r.h(),
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        let edge = d(2).max(1);
        let outer = area(a.l - edge, a.t - edge, a.w() + edge * 2, a.h() + edge * 2);
        let controls = Self {
            frame: Surface::new(bar.w(), bar.h()).ok_or("无法分配录屏控制条。")?,
            hwnd: make(bar, 0),
            border: make(outer, WS_EX_TRANSPARENT | WS_EX_NOACTIVATE),
            buttons: [(170, 82), (260, 108), (376, 66)].map(|(x, w)| area(d(x), d(4), d(w), d(24))),
            size: (a.w(), a.h()),
            dpi: e.state.dpi,
            last: None,
        };
        if controls.hwnd.is_null() || controls.border.is_null() {
            return Err("无法创建录屏控制条。".into());
        }
        let ring = CreateRectRgn(0, 0, outer.w(), outer.h());
        let hole = CreateRectRgn(edge, edge, edge + a.w(), edge + a.h());
        let valid =
            !ring.is_null() && !hole.is_null() && CombineRgn(ring, ring, hole, RGN_DIFF) > 0;
        DeleteObject(hole);
        if !valid || SetWindowRgn(controls.border, ring, 0) == 0 {
            DeleteObject(ring);
            return Err("无法创建录屏边框。".into());
        }
        let clip = CreateRoundRectRgn(0, 0, bar.w() + 1, bar.h() + 1, d(16), d(16));
        if SetWindowRgn(controls.hwnd, clip, 0) == 0 {
            DeleteObject(clip);
        }
        if SetLayeredWindowAttributes(controls.hwnd, 0, 235, LWA_ALPHA) == 0
            || SetLayeredWindowAttributes(controls.border, 0, 255, LWA_ALPHA) == 0
        {
            return Err("无法显示录屏控件。".into());
        }
        if overlap && SetWindowDisplayAffinity(controls.hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
            return Err("无法从画面排除控制条，请在选区外预留控制条空间。".into());
        }
        Ok(controls)
    }
    pub unsafe fn show(&mut self) {
        ShowWindow(self.border, SW_SHOWNOACTIVATE);
        ShowWindow(self.hwnd, SW_SHOW);
        SetForegroundWindow(self.hwnd);
        self.update(Duration::ZERO, false);
    }
    pub fn key(&self, p: Point) -> u16 {
        self.buttons
            .iter()
            .position(|a| a.contains(p))
            .map_or(0, |i| [VK_SPACE, VK_RETURN, VK_ESCAPE][i])
    }
    pub unsafe fn present(&self) {
        present(self.hwnd, &self.frame, self.frame.w, self.frame.h);
    }
    pub unsafe fn update(&mut self, time: Duration, paused: bool) {
        let tick = (time.as_millis() / 80) as u64;
        if self.last == Some((tick, paused)) {
            return;
        }
        self.last = Some((tick, paused));
        let d = |x: i32| (x * self.dpi + 48) / 96;
        let pulse = if paused {
            1.0
        } else {
            0.78 + 0.22 * (time.as_secs_f32() * 4.).cos()
        };
        SetLayeredWindowAttributes(self.border, 0, (pulse * 255.) as u8, LWA_ALPHA);
        let f = &mut self.frame;
        f.pixels().fill(0x1e293b);
        let dot = if paused { 0xf59e0b } else { BRAND };
        let r = d(4);
        let halo = d(4 + (pulse * 3.).round() as i32);
        for (radius, color) in [(halo, if paused { 0x584a2d } else { 0x5d415d }), (r, dot)] {
            raster::rounded(
                f,
                area(d(14) - radius, d(16) - radius, 2 * radius, 2 * radius),
                radius,
                color,
                0,
                color,
            );
        }
        let sec = time.as_secs();
        let label = format!(
            "{:02}:{:02} · {}×{}",
            sec / 60,
            sec % 60,
            self.size.0,
            self.size.1
        );
        draw::label(f, area(d(22), 0, d(144), d(32)), &label, d(12), 0xf8fafc);
        for (i, (button, text)) in self
            .buttons
            .into_iter()
            .zip([
                if paused {
                    "Space 继续"
                } else {
                    "Space 暂停"
                },
                "Enter 停止并预览",
                "Esc 取消",
            ])
            .enumerate()
        {
            let (border, bg, fg) = if i == 1 {
                (BRAND, BRAND, 0x1a121b)
            } else {
                (0x5c6471, 0x394353, 0xf8fafc)
            };
            raster::rounded(f, button, d(5), border, d(1), bg);
            draw::label(f, button, text, d(11), fg);
        }
        self.present();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoids_selection_when_space_is_available() {
        let screen = area(0, 0, 1280, 900);
        for a in [
            area(30, 80, 800, 600),
            area(40, 0, 1024, 700),
            area(0, 0, 600, 900),
            area(700, 0, 580, 900),
        ] {
            let (r, overlap) = position(a, screen, |v| v);
            assert!(!overlap && (r.r <= a.l || r.l >= a.r || r.b <= a.t || r.t >= a.b));
        }
        assert!(position(screen, screen, |v| v).1);
    }

    #[test]
    #[ignore = "captures the native recording controls"]
    fn stitch_record() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut e = crate::native::tests::sample();
            let hwnd = window(&mut e).unwrap();
            let toolbar = bars(&e).0;
            e.motion(pt(toolbar.l + 509, toolbar.t + 20));
            assert!(e.render(true));
            present(hwnd, &e.frame, e.frame.w, e.frame.h);
            let mut shot = Surface::new(e.frame.w, e.frame.h).unwrap();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
            assert_ne!(
                SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize),
                0
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            shot.encode(
                std::fs::File::create("../../target/capture-record-button-client.png").unwrap(),
            )
            .unwrap();
            let mut bar = Controls::new(&e).unwrap();
            bar.show();
            assert_eq!(bar.key(pt(210, 16)), VK_SPACE);
            assert_eq!(bar.key(pt(300, 16)), VK_RETURN);
            assert_eq!(bar.key(pt(402, 16)), VK_ESCAPE);
            for (paused, name) in [(false, "active"), (true, "paused")] {
                bar.update(Duration::from_secs(14), paused);
                let mut shot = Surface::new(bar.frame.w, bar.frame.h).unwrap();
                let dc = GetDC(bar.hwnd);
                assert_ne!(BitBlt(shot.dc, 0, 0, shot.w, shot.h, dc, 0, 0, SRCCOPY), 0);
                GdiFlush();
                ReleaseDC(bar.hwnd, dc);
                shot.encode(
                    std::fs::File::create(format!("../../target/capture-record-{name}-client.png"))
                        .unwrap(),
                )
                .unwrap();
            }
            drop(bar);
            DestroyWindow(hwnd);
        }
    }
}
