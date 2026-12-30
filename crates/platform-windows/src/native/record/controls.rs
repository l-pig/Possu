use super::*;
use possu_capture::{raster, window::controls_position};
use possu_core::brand::BRAND;

enum Border {
    Editor(Box<ToolWindow>, [Area; 4]),
    Strips(Box<[ToolWindow; 4]>),
}
impl Border {
    fn windows(&self) -> &[ToolWindow] {
        match self {
            Self::Editor(owner, _) => std::slice::from_ref(owner.as_ref()),
            Self::Strips(windows) => windows.as_ref(),
        }
    }
    fn paint(&self, alpha: u8) -> bool {
        let damage: &[Area] = match self {
            Self::Editor(_, strips) => strips,
            Self::Strips(_) => &[],
        };
        self.windows().iter().all(|window| {
            backend::border_opacity(window, alpha)
                && window.fill_border(possu_core::brand::CAPTURE_FOCUS, damage)
        })
    }
}
pub(super) struct Controls {
    pub window: ToolWindow,
    border: Border,
    exclude_bar: bool,
    exclude_edges: [bool; 4],
    frame: Surface,
    buttons: [Area; 3],
    size: (i32, i32),
    dpi: i32,
    last: Option<(u64, bool)>,
}
impl Controls {
    pub fn new(e: &Editor, owner: Option<ToolWindow>) -> Result<Self, String> {
        let a = e.state.sel;
        let d = |v| e.state.px(v);
        let (bar, overlap) = controls_position(a, e.monitor(), d);
        let make = |role, r: Area| {
            create(role, area(e.origin.x + r.l, e.origin.y + r.t, r.w(), r.h()))
                .ok_or("无法创建录屏控制条。")
        };
        let edge = d(2).max(1);
        let screen = e
            .monitors
            .iter()
            .map(|m| m.rect)
            .find(|m| m.l <= a.l && m.t <= a.t && m.r >= a.r && m.b >= a.b)
            .unwrap_or(e.state.bounds);
        let [top, bottom, left, right] = possu_capture::window::border_strips(a, screen, edge);
        let overlaps = |r: Area| r.l < a.r && r.r > a.l && r.t < a.b && r.b > a.t;
        let window = make(Role::Controls, bar)?;
        let strips = [top, bottom, left, right];
        let border = if let Some(owner) = owner {
            let outer = Area {
                l: top.l,
                t: top.t,
                r: bottom.r,
                b: bottom.b,
            };
            let inner = Area {
                l: left.r,
                t: top.b,
                r: right.l,
                b: bottom.t,
            };
            // Reuse the visible editor: opening new windows here would animate
            // all four edges independently after a blank desktop frame.
            if backend::clip_window(&owner, outer, inner, None).is_err() {
                return Err("无法显示录屏边框。".into());
            }
            let owner = owner.into_border(&window).ok_or("无法初始化录屏边框。")?;
            Border::Editor(Box::new(owner), strips)
        } else {
            // Re-record from history has no editor surface to inherit.
            let make_strip = |r| make(Role::Border, r);
            Border::Strips(Box::new([
                make_strip(top)?,
                make_strip(bottom)?,
                make_strip(left)?,
                make_strip(right)?,
            ]))
        };
        Ok(Self {
            frame: Surface::software(bar.w(), bar.h()).ok_or("无法分配录屏控制条。")?,
            window,
            border,
            exclude_bar: overlap,
            exclude_edges: strips.map(overlaps),
            buttons: [(170, 82), (260, 108), (376, 66)].map(|(x, w)| area(d(x), d(4), d(w), d(24))),
            size: (a.w(), a.h()),
            dpi: e.state.dpi,
            last: None,
        })
    }
    fn overlapping_windows(&self) -> impl Iterator<Item = &ToolWindow> {
        let edges = self.border.windows();
        self.exclude_bar.then_some(&self.window).into_iter().chain(
            edges.iter().enumerate().filter_map(|(i, window)| {
                let overlap = if edges.len() == 1 {
                    self.exclude_edges.contains(&true)
                } else {
                    self.exclude_edges[i]
                };
                overlap.then_some(window)
            }),
        )
    }
    pub fn show(&mut self) -> Result<(), String> {
        // Protect before showing: the compositor can otherwise retain an
        // unprotected first frame even when the subsequent query succeeds.
        for window in self.overlapping_windows() {
            window.window().set_content_protected(true);
        }
        if let Border::Strips(windows) = &self.border {
            for strip in windows.iter() {
                strip.show();
            }
        }
        self.window.show();
        if !backend::style_controls(&self.window, 235) || !self.border.paint(255) {
            return Err("无法显示录屏控件。".into());
        }
        if !self
            .overlapping_windows()
            .all(backend::excluded_from_capture)
        {
            return Err("无法从画面排除录屏控件，请在选区外预留控制条和边框空间。".into());
        }
        self.update(Duration::ZERO, false);
        Ok(())
    }
    pub fn key(&self, p: Point) -> Option<Key> {
        self.buttons
            .iter()
            .position(|a| a.contains(p))
            .map(|i| [Key::Space, Key::Enter, Key::Escape][i])
    }
    pub fn present(&self) {
        self.window
            .present(self.frame.rgb(), (self.frame.w, self.frame.h));
    }
    pub fn update(&mut self, time: Duration, paused: bool) {
        let tick = (time.as_millis() / 80) as u64;
        // The system may paint a non-client frame on deactivation without
        // a focus or redraw event. The recording clock is frozen while paused,
        // so re-present the small cached toolbar without re-rendering it.
        if self.last == Some((tick, paused)) {
            if paused && !self.window.window().has_focus() {
                self.present();
            }
            return;
        }
        self.last = Some((tick, paused));
        let d = |x: i32| (x * self.dpi + 48) / 96;
        let pulse = if paused {
            1.0
        } else {
            0.78 + 0.22 * (time.as_secs_f32() * 4.).cos()
        };
        if tick != 0 || paused {
            self.border.paint((pulse * 255.) as u8);
        }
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
        let width = f.w as usize;
        possu_capture::window::mask_corners(f.pixels(), width, d(8) as usize, 0xffffff);
        self.present();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "captures the native recording controls"]
    fn stitch_record() {
        unsafe {
            possu_capture::overlay::initialize(session::configure_loop).unwrap();
            let mut e = crate::native::tests::sample();
            let hwnd_owner = window(&mut e).unwrap();
            let hwnd = hwnd_owner.raw();
            let toolbar = bars(&e).0;
            e.motion(pt(toolbar.l + 509, toolbar.t + 20));
            assert!(e.render(true));
            hwnd_owner.present(e.frame.rgb(), (e.frame.w, e.frame.h));
            let mut shot = backend::snapshot(hwnd, e.frame.w, e.frame.h);
            shot.encode(
                std::fs::File::create("../../target/capture-record-button-client.png").unwrap(),
            )
            .unwrap();
            let mut bar = Controls::new(&e, None).unwrap();
            bar.show().unwrap();
            let mut alpha = 0;
            assert_ne!(
                GetLayeredWindowAttributes(bar.window.raw(), null_mut(), &mut alpha, null_mut()),
                0
            );
            assert_eq!(alpha, 235);
            for strip in bar.border.windows() {
                assert!(
                    strip.window().inner_size().width == 2
                        || strip.window().inner_size().height == 2
                );
            }
            assert_eq!(bar.key(pt(210, 16)), Some(Key::Space));
            assert_eq!(bar.key(pt(300, 16)), Some(Key::Enter));
            assert_eq!(bar.key(pt(402, 16)), Some(Key::Escape));
            for (paused, name) in [(false, "active"), (true, "paused")] {
                bar.update(Duration::from_secs(14), paused);
                let mut shot = Surface::new(bar.frame.w, bar.frame.h).unwrap();
                let dc = GetDC(bar.window.raw());
                assert_ne!(
                    BitBlt(shot.dc(), 0, 0, shot.w, shot.h, dc, 0, 0, SRCCOPY),
                    0
                );
                GdiFlush();
                ReleaseDC(bar.window.raw(), dc);
                shot.encode(
                    std::fs::File::create(format!("../../target/capture-record-{name}-client.png"))
                        .unwrap(),
                )
                .unwrap();
            }
            // Transfer activation without touching the user's mouse. While
            // paused the timer does not redraw the toolbar to hide a caption.
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                GetActiveWindow, SetActiveWindow, SetFocus,
            };
            let controls = bar.window.raw();
            let _timer = bar.window.timer(TIMER, 80);
            for (paused, name) in [(true, "paused"), (false, "active")] {
                SetActiveWindow(controls);
                SetFocus(controls);
                assert_eq!(GetActiveWindow(), controls);
                bar.update(
                    Duration::from_millis(if paused { 14000 } else { 13900 }),
                    paused,
                );
                SetActiveWindow(hwnd);
                SetFocus(hwnd);
                assert_eq!(GetActiveWindow(), hwnd);
                loop {
                    match bar.window.event().unwrap() {
                        Event::Timer(TIMER) => break,
                        Event::Paint => bar.present(),
                        _ => {}
                    }
                }
                bar.update(Duration::from_secs(14), paused);
                let mut shot = Surface::new(bar.frame.w, bar.frame.h).unwrap();
                let dc = GetWindowDC(controls);
                assert_ne!(
                    BitBlt(shot.dc(), 0, 0, shot.w, shot.h, dc, 0, 0, SRCCOPY),
                    0
                );
                GdiFlush();
                ReleaseDC(controls, dc);
                shot.encode(
                    std::fs::File::create(format!(
                        "../../target/capture-record-{name}-inactive.png"
                    ))
                    .unwrap(),
                )
                .unwrap();
                for y in 0..bar.frame.h as usize {
                    let w = bar.frame.w as usize;
                    let row = y * w + 16..(y + 1) * w - 16;
                    assert!(
                        shot.rgb()[row.clone()]
                            .iter()
                            .zip(&bar.frame.rgb()[row])
                            .all(|(a, b)| (a ^ b) & 0xffffff == 0),
                        "native caption at row {y}"
                    );
                }
                assert_eq!(
                    GetWindowLongPtrW(controls, GWL_STYLE) as u32
                        & (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX),
                    0
                );
            }
            drop(bar);
            drop(hwnd_owner);
        }
    }
}
