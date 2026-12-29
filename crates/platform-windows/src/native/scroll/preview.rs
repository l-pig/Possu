use super::*;

pub(super) struct Preview {
    viewport: Area,
    buttons: [Area; 4],
    offset: i32,
    limit: i32,
    width: i32,
    height: i32,
}
impl Preview {
    pub(super) fn new(e: &Editor, image: &Surface) -> Self {
        let screen = e.monitor();
        let d = |x| e.state.px(x);
        let w = image.w.min((screen.w() - d(64)).max(1));
        let h = ((image.h as i64 * w as i64) / image.w as i64).max(1) as i32;
        let shown = h.min((screen.h() - d(112)).max(1));
        let x = screen.l + (screen.w() - w) / 2;
        let y = screen.t + (screen.h() - shown - d(56)) / 2;
        let viewport = area(x, y, w, shown);
        let left = screen.l + (screen.w() - d(600)) / 2;
        let button = |x, width| area(left + d(x), viewport.b + d(14), d(width), d(30));
        Self {
            viewport,
            buttons: [
                button(202, 85),
                button(289, 110),
                button(401, 85),
                button(488, 106),
            ],
            offset: 0,
            limit: h - shown,
            width: w,
            height: h,
        }
    }
    pub(super) fn scroll(&mut self, delta: i32) {
        self.offset = (self.offset + delta).clamp(0, self.limit);
    }
    pub(super) unsafe fn render(&self, e: &mut Editor, image: &Surface) {
        let d = |x: i32| (x * e.state.dpi + 48) / 96;
        let v = self.viewport;
        e.frame.pixels().copy_from_slice(&e.dim);
        let dc = e.frame.dc;
        let saved = SaveDC(dc);
        IntersectClipRect(dc, v.l, v.t, v.r, v.b);
        SetStretchBltMode(dc, HALFTONE);
        StretchBlt(
            dc,
            v.l,
            v.t - self.offset,
            self.width,
            self.height,
            image.dc,
            0,
            0,
            image.w,
            image.h,
            SRCCOPY,
        );
        RestoreDC(dc, saved);
        if self.limit > 0 {
            let h = ((v.h() as i64 * v.h() as i64 / self.height as i64) as i32).max(d(16));
            let top = v.t + (v.h() - h) * self.offset / self.limit;
            raster::rounded(
                &mut e.frame,
                area(v.r + d(6), top, d(4), h),
                d(2),
                BRAND,
                0,
                BRAND,
            );
        }
        let panel = area(self.buttons[0].l - d(202), v.b + d(9), d(600), d(40));
        raster::rounded(&mut e.frame, panel, d(8), 0xcfd1df, d(1), 0xffffff);
        draw::label(
            &mut e.frame,
            area(panel.l, panel.t, d(202), panel.h()),
            &format!("长截图预览 · {} × {} px", image.w, image.h),
            d(12),
            0x1e293b,
        );
        for (i, (a, label)) in self
            .buttons
            .into_iter()
            .zip(["贴图 F3", "保存 Ctrl+S", "取消 Esc", "复制 Ctrl+C"])
            .enumerate()
        {
            if i == 3 {
                raster::rounded(&mut e.frame, a, d(7), BRAND, 0, BRAND);
            }
            draw::label(
                &mut e.frame,
                a,
                label,
                d(12),
                if i == 3 { ON_BRAND } else { 0x1e293b },
            );
        }
    }
}
pub(super) unsafe fn run(hwnd: HWND, e: &mut Editor, mut image: Surface) -> Exit {
    let mut view = Preview::new(e, &image);
    let mut drag = None;
    let mut msg = MSG::default();
    view.render(e, &image);
    show(hwnd, e);
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut key = 0;
        match msg.message {
            WM_DISPLAYCHANGE | WM_RBUTTONUP => key = VK_ESCAPE,
            WM_PAINT => {
                show(hwnd, e);
                continue;
            }
            WM_KEYDOWN => {
                let k = msg.wParam as u16;
                match k {
                    VK_ESCAPE | VK_F3 | VK_RETURN => key = k,
                    VK_C | VK_T | VK_S if down(VK_CONTROL) => key = k,
                    VK_UP => view.scroll(-e.state.px(48)),
                    VK_DOWN => view.scroll(e.state.px(48)),
                    VK_NEXT => view.scroll(view.viewport.h()),
                    VK_PRIOR => view.scroll(-view.viewport.h()),
                    VK_HOME => view.offset = 0,
                    VK_END => view.offset = view.limit,
                    _ => continue,
                }
            }
            WM_MOUSEWHEEL => {
                view.scroll(-((msg.wParam >> 16) as i16 as i32) * e.state.px(96) / 120)
            }
            WM_LBUTTONDOWN => {
                let p = point(&msg);
                if let Some(i) = view.buttons.iter().position(|r| r.contains(p)) {
                    key = [VK_F3, VK_S, VK_ESCAPE, VK_C][i];
                } else if view.viewport.contains(p) {
                    SetCapture(hwnd);
                    drag = Some(p.y);
                }
            }
            WM_MOUSEMOVE if drag.is_some() => {
                let y = point(&msg).y;
                if let Some(last) = drag.replace(y) {
                    view.scroll(last - y);
                }
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if drag.take().is_some() {
                    ReleaseCapture();
                }
                continue;
            }
            _ => {
                DispatchMessageW(&msg);
                continue;
            }
        }
        if key != 0 && drag.take().is_some() {
            ReleaseCapture();
        }
        match key {
            VK_ESCAPE => return Exit::Back,
            VK_T | VK_F3 => return Exit::Pin(image),
            VK_RETURN | VK_C => {
                let all = area(0, 0, image.w, image.h);
                if image.clipboard(hwnd, all) {
                    return Exit::Done;
                }
                alert(hwnd, "剪贴板不可用，请重试。");
            }
            VK_S => match image.save(hwnd) {
                Some(true) => return Exit::Done,
                Some(false) => alert(hwnd, "无法保存 PNG，请检查路径和可用空间。"),
                None => {}
            },
            _ => {}
        }
        view.render(e, &image);
        show(hwnd, e);
    }
    Exit::Done
}
