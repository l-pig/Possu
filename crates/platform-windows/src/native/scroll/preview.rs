use super::*;

pub(super) struct Preview {
    viewport: Area,
    pub(super) buttons: [Area; 4],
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
        image.scale_into(
            &mut e.frame,
            area(v.l, v.t - self.offset, self.width, self.height),
            v,
        );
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
pub(super) unsafe fn run(window: &ToolWindow, e: &mut Editor, mut image: Surface) -> Exit {
    let mut view = Preview::new(e, &image);
    let mut drag = None;
    view.render(e, &image);
    show(window, e);
    while let Some(event) = window.event() {
        let mut key = None;
        match event {
            Event::Close | Event::Cancel => return Exit::Done,
            Event::DisplayChanged => return Exit::Back,
            Event::Paint => {
                show(window, e);
                continue;
            }
            Event::Key { key: k, ctrl, .. } => match k {
                Key::Escape | Key::F3 | Key::Enter => key = Some(k),
                Key::C | Key::T | Key::S if ctrl => key = Some(k),
                Key::Up => view.scroll(-e.state.px(48)),
                Key::Down => view.scroll(e.state.px(48)),
                Key::PageDown => view.scroll(view.viewport.h()),
                Key::PageUp => view.scroll(-view.viewport.h()),
                Key::Home => view.offset = 0,
                Key::End => view.offset = view.limit,
                _ => continue,
            },
            Event::Wheel { delta, .. } => view.scroll(-(delta as i32) * e.state.px(96) / 120),
            Event::Press(p) => {
                if let Some(i) = view.buttons.iter().position(|r| r.contains(p)) {
                    key = Some([Key::F3, Key::S, Key::Escape, Key::C][i]);
                } else if view.viewport.contains(p) {
                    drag = Some(p.y);
                }
            }
            Event::Move(p) if drag.is_some() => {
                let y = p.y;
                if let Some(last) = drag.replace(y) {
                    view.scroll(last - y);
                }
            }
            Event::Release => {
                drag = None;
                continue;
            }
            _ => continue,
        }
        if key.is_some() {
            drag = None;
        }
        match key {
            Some(Key::Escape) => return Exit::Done,
            Some(Key::T | Key::F3) => return Exit::Pin(image),
            Some(Key::Enter | Key::C) => {
                let all = area(0, 0, image.w, image.h);
                if image.clipboard(all) {
                    return Exit::Done;
                }
                alert("剪贴板不可用，请重试。");
            }
            Some(Key::S) => match image.save() {
                Some(true) => return Exit::Done,
                Some(false) => alert("无法保存 PNG，请检查路径和可用空间。"),
                None => {}
            },
            _ => {}
        }
        view.render(e, &image);
        show(window, e);
    }
    Exit::Done
}
