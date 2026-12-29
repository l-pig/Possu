//! A modal operation on the capture window. The frozen editor and its undo
//! stack remain untouched until a long image has actually been exported.
use super::*;
use possu_capture::{
    raster,
    scroll::{Stitcher, Update},
};
use possu_core::brand::{BRAND, ON_BRAND};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
mod preview;

const TIMER: usize = 90;
pub(super) enum Exit {
    Back,
    Done,
    Pin(Surface),
}

fn point(msg: &MSG) -> Point {
    pt(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32)
}
unsafe fn show(hwnd: HWND, e: &Editor) {
    present(hwnd, &e.frame, e.frame.w, e.frame.h);
}

// Windows owns the region after a successful SetWindowRgn. Never grab a
// frame if the hole couldn't be created or the user changed the target.
struct Hole(HWND);
impl Drop for Hole {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.0, TIMER);
            if GetCapture() == self.0 {
                ReleaseCapture();
            }
            SetWindowRgn(self.0, null_mut(), 1);
        }
    }
}
impl Hole {
    unsafe fn expose(&self, e: &Editor, bar: Option<Area>) -> bool {
        let s = e.state.sel;
        let r = CreateRectRgn(0, 0, e.frame.w, e.frame.h);
        if r.is_null() {
            return false;
        }
        let combine = |a: Area, op| {
            let region = CreateRectRgn(a.l, a.t, a.r, a.b);
            if region.is_null() {
                return false;
            }
            let valid = CombineRgn(r, r, region, op) != 0;
            DeleteObject(region);
            valid
        };
        if !combine(s, RGN_DIFF)
            || bar.is_some_and(|a| !combine(a, RGN_OR))
            || SetWindowRgn(self.0, r, 1) == 0
        {
            DeleteObject(r);
            return false;
        }
        true
    }
}

unsafe fn grab(image: &mut Surface, origin: POINT) -> bool {
    GdiFlush();
    DwmFlush();
    let dc = GetDC(null_mut());
    if dc.is_null() {
        return false;
    }
    let ok = BitBlt(
        image.dc,
        0,
        0,
        image.w,
        image.h,
        dc,
        origin.x,
        origin.y,
        SRCCOPY | CAPTUREBLT,
    );
    ReleaseDC(null_mut(), dc);
    ok != 0
}

unsafe fn wheel(target: HWND, p: POINT, delta: i16) -> bool {
    let coords = (p.x as u16 as u32) | ((p.y as u16 as u32) << 16);
    PostMessageW(
        target,
        WM_MOUSEWHEEL,
        (delta as u16 as usize) << 16,
        coords as isize,
    ) != 0
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Auto,
    Paused,
    Manual,
    Retry,
    Limit,
}

fn status_area(e: &Editor) -> Area {
    let a = e.state.sel;
    let screen = e.monitor();
    let d = |x| e.state.px(x);
    let (w, h) = (d(600).min(screen.w()), d(36));
    let x = (a.r - w).clamp(screen.l, screen.r - w);
    let y = if a.b + d(8) + h <= screen.b {
        a.b + d(8)
    } else if a.t - h - d(8) >= screen.t {
        a.t - h - d(8)
    } else {
        screen.t + d(8)
    };
    area(x, y, w, h)
}

fn status(e: &mut Editor, phase: Phase, frames: usize, height: usize) -> [Area; 3] {
    let bar = status_area(e);
    let d = |x| e.state.px(x);
    let buttons = [
        area(bar.r - d(282), bar.t, d(98), bar.h()),
        area(bar.r - d(184), bar.t, d(114), bar.h()),
        area(bar.r - d(70), bar.t, d(70), bar.h()),
    ];
    let name = match phase {
        Phase::Auto => "长截屏拼接中",
        Phase::Paused => "已暂停",
        Phase::Manual => "手动滚动",
        Phase::Retry => "未对齐，请回滚补帧",
        Phase::Limit => "已达上限，请结束",
    };
    let text = format!(
        "{name} · 第 {frames} 帧 · {} × {height} px",
        e.state.sel.w()
    );
    let size = d(12);
    raster::rounded(&mut e.frame, bar, d(7), 0x1e293b, 0, 0x1e293b);
    draw::label(
        &mut e.frame,
        area(bar.l, bar.t, buttons[0].l - bar.l, bar.h()),
        &text,
        size,
        0xffffff,
    );
    for (a, label) in buttons.into_iter().zip([
        if phase == Phase::Auto {
            "Space 暂停"
        } else {
            "Space 继续"
        },
        "Enter 结束预览",
        "Esc 取消",
    ]) {
        draw::label(
            &mut e.frame,
            a,
            label,
            size,
            if label.starts_with("Enter") {
                BRAND
            } else {
                0xffffff
            },
        );
    }
    buttons
}

// Use the captured pixels for matching. Only after stitching is complete
// rasterize the original annotations once at the top of the final document.
unsafe fn compose(e: &mut Editor, doc: Stitcher) -> Option<Surface> {
    let a = e.state.sel;
    let mut out = Surface::new(a.w(), doc.height() as i32)?;
    out.pixels().copy_from_slice(doc.pixels());
    drop(doc);
    let first = area(0, 0, a.w(), a.h());
    if !e.frame.copy(&mut out, first, a.l, a.t) {
        return None;
    }
    draw::annotations(&mut e.frame, a, &e.state.history, None, None, None);
    out.copy(&mut e.frame, a, 0, 0).then_some(out)
}

pub(super) unsafe fn run(hwnd: HWND, e: &mut Editor, cursors: &mut cursor::Cursors) -> Exit {
    let a = e.state.sel;
    if a.w() < 16 || a.h() < 32 {
        alert(hwnd, "长截图选区至少需要 16 × 32 像素。");
        return Exit::Back;
    }
    let capture = collect_frames(hwnd, e, cursors);
    cursors.set(e, cursor::Kind::Pointer);
    match capture {
        Ok(Some(doc)) => match compose(e, doc) {
            Some(image) => preview::run(hwnd, e, image),
            None => {
                alert(hwnd, "无法生成长图，请缩小选区或减少滚动长度。");
                Exit::Back
            }
        },
        Ok(None) => Exit::Back,
        Err(reason) => {
            alert(hwnd, reason);
            Exit::Back
        }
    }
}

unsafe fn collect_frames(
    hwnd: HWND,
    e: &mut Editor,
    cursors: &mut cursor::Cursors,
) -> Result<Option<Stitcher>, &'static str> {
    let a = e.state.sel;
    let mut pos = screen_point(pt(a.l + a.w() / 2, a.t + a.h() / 2), e.origin);
    let origin = screen_point(pt(a.l, a.t), e.origin);
    let mut image = Surface::new(a.w(), a.h()).ok_or("选区过大，无法抓取。")?;
    let bar = status_area(e);
    let overlap = bar.t < a.b && bar.b > a.t && bar.l < a.r && bar.r > a.l;
    let hole = Hole(hwnd);
    if !hole.expose(e, None) {
        return Err("无法透出选区。");
    }
    if !grab(&mut image, origin) {
        return Err("无法读取滚动窗口。");
    }
    let mut target = WindowFromPoint(pos);
    if target.is_null() || target == hwnd || target == GetDesktopWindow() {
        return Err("未找到滚动窗口，请将选区中心对准页面正文。");
    }
    #[cfg(test)]
    assert_eq!(
        target, e.windows[0].0,
        "only drive the synthetic scroll fixture"
    );
    let root = GetAncestor(target, GA_ROOT);
    // A shell-launched topmost tool window may be visible before Windows
    // grants it foreground activation. Stop if the user switches away.
    let mut foreground = GetForegroundWindow();
    let mut doc = Stitcher::new(a.w() as usize, image.pixels()).ok_or("选区超出长截图容量。")?;
    let mut frames = 1;
    let mut phase = Phase::Auto;
    let mut still = 0;
    let mut misses = 0;
    let mut step = 120i16;
    // Only reverse wheel input we sent ourselves. A manual gesture always
    // owns the viewport, even when the last two captures failed to align.
    let mut reversible = 0i16;
    let mut pending = Some(-step);
    let mut msg = MSG::default();
    // The aperture remains live. Only the status strip may need to be
    // temporarily removed on a full-height selection.
    e.frame.pixels().copy_from_slice(&e.dim);
    SetCapture(hwnd);
    let mut buttons = status(e, phase, frames, doc.height());
    if overlap && !hole.expose(e, Some(bar)) {
        return Err("无法显示长截图控制栏。");
    }
    show(hwnd, e);
    if SetTimer(hwnd, TIMER, 360, None) == 0 {
        return Err("无法启动滚动计时器。");
    }
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.hwnd != hwnd {
            DispatchMessageW(&msg);
            continue;
        }
        let mut key = 0;
        match msg.message {
            #[cfg(test)]
            WM_TIMER if msg.wParam == 9090 => panic!("scroll timeout"),
            WM_DISPLAYCHANGE | WM_RBUTTONUP => break,
            WM_PAINT => {
                show(hwnd, e);
                continue;
            }
            WM_KEYDOWN if msg.lParam & (1 << 30) == 0 => key = msg.wParam as u16,
            WM_MOUSEMOVE => {
                let p = point(&msg);
                cursors.set(
                    e,
                    if a.contains(p) && !bar.contains(p) {
                        cursor::Kind::Scroll
                    } else {
                        cursor::Kind::Pointer
                    },
                );
                continue;
            }
            WM_LBUTTONDOWN | WM_MOUSEWHEEL => {
                // Wheel coordinates are screen-relative, clicks are client-relative.
                let wheel_input = msg.message == WM_MOUSEWHEEL;
                let mut mouse = point(&msg);
                if wheel_input {
                    mouse = pt(mouse.x - e.origin.x, mouse.y - e.origin.y);
                }
                if !wheel_input && let Some(i) = buttons.iter().position(|b| b.contains(mouse)) {
                    key = [VK_SPACE, VK_RETURN, VK_ESCAPE][i];
                } else if phase != Phase::Limit {
                    if a.contains(mouse) && !bar.contains(mouse) {
                        let next = screen_point(mouse, e.origin);
                        let candidate = WindowFromPoint(next);
                        if candidate.is_null() || GetAncestor(candidate, GA_ROOT) != root {
                            continue;
                        }
                        #[cfg(test)]
                        assert_eq!(candidate, e.windows[0].0);
                        pos = next;
                        target = candidate;
                    } else if !wheel_input {
                        continue;
                    }
                    reversible = 0;
                    still = 0;
                    misses = 0;
                    if wheel_input {
                        phase = Phase::Manual;
                        let delta = (msg.wParam >> 16) as i16;
                        pending = Some(delta.clamp(-120, 120));
                    } else if phase != Phase::Paused {
                        phase = Phase::Auto;
                        pending = Some(-step);
                    }
                }
            }
            WM_TIMER if msg.wParam == TIMER && phase != Phase::Limit => {
                if phase == Phase::Paused {
                    continue;
                }
                if overlap && !hole.expose(e, None) {
                    return Ok(Some(doc));
                }
                let same =
                    IsWindow(target) != 0 && GetAncestor(WindowFromPoint(pos), GA_ROOT) == root;
                let current = GetForegroundWindow();
                if current == hwnd {
                    foreground = hwnd;
                }
                if !same || current != foreground || !grab(&mut image, origin) {
                    return Ok(Some(doc));
                }
                match doc.push(image.pixels()) {
                    Update::Added(rows) => {
                        reversible = 0;
                        if rows * 3 > a.h() as usize * 2 {
                            step = (step / 2).max(30);
                        }
                        frames += 1;
                        still = 0;
                        misses = 0;
                        if phase == Phase::Retry {
                            phase = Phase::Manual;
                        }
                        if phase == Phase::Auto {
                            pending = Some(-step);
                        }
                    }
                    Update::Unchanged => {
                        misses = 0;
                        if phase == Phase::Retry {
                            phase = Phase::Manual;
                        } else if phase == Phase::Auto && pending.is_none() {
                            still += 1;
                            if still >= 3 {
                                if frames > 1 {
                                    return Ok(Some(doc));
                                }
                                phase = Phase::Manual;
                            } else if still == 2 {
                                pending = Some(-step);
                            }
                        }
                    }
                    Update::Unmatched => {
                        misses += 1;
                        if misses >= 2 {
                            if phase == Phase::Auto && reversible > 0 && step > 30 {
                                // A large wheel jump can skip the whole viewport.
                                // Back up part of that step and retry at lower speed.
                                step /= 2;
                                let back = step.min(reversible);
                                pending = Some(back);
                                reversible -= back;
                                misses = 0;
                                still = 0;
                            } else {
                                phase = Phase::Retry;
                            }
                        }
                    }
                    Update::Limit => {
                        phase = Phase::Limit;
                        pending = None;
                    }
                }
                if let Some(delta) = pending.take() {
                    if !wheel(target, pos, delta) {
                        phase = Phase::Manual;
                    } else if phase == Phase::Auto && delta < 0 {
                        misses = 0;
                        reversible = -delta;
                    }
                }
                if overlap && !hole.expose(e, Some(bar)) {
                    return Ok(Some(doc));
                }
            }
            _ => {
                DispatchMessageW(&msg);
                continue;
            }
        }
        match key {
            VK_ESCAPE => break,
            VK_RETURN => {
                // Enter may arrive between a wheel event and the next timer.
                // Try that final viewport, never discard an accepted frame.
                if phase != Phase::Limit
                    && (!overlap || hole.expose(e, None))
                    && GetAncestor(WindowFromPoint(pos), GA_ROOT) == root
                    && grab(&mut image, origin)
                {
                    doc.push(image.pixels());
                }
                return Ok(Some(doc));
            }
            VK_SPACE if phase != Phase::Limit => {
                pending = None;
                if phase == Phase::Auto {
                    phase = Phase::Paused;
                } else {
                    phase = Phase::Auto;
                    reversible = 0;
                    still = 0;
                    misses = 0;
                }
            }
            _ => {}
        }
        buttons = status(e, phase, frames, doc.height());
        show(hwnd, e);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::tests::sample;

    fn page(w: i32, h: i32) -> Surface {
        let mut doc = Surface::new(w, h).unwrap();
        doc.pixels().fill(0xffffff);
        for i in 0..h / 52 + 1 {
            let row = area(0, i * 52, w, 52);
            let bg = if i % 2 == 0 { 0xf8fafc } else { 0xfff4f8 };
            raster::rounded(&mut doc, row, 0, bg, 0, bg);
            draw::label(
                &mut doc,
                area(0, i * 52, 180, 52),
                &format!("Possu 记录 {:03}", i + 1),
                16,
                0x1e293b,
            );
            draw::label(
                &mut doc,
                area(200, i * 52, 230, 52),
                &format!("项目文档 · 第 {} 页", i + 1),
                14,
                0x475569,
            );
            draw::label(
                &mut doc,
                area(w - 150, i * 52, 130, 52),
                &format!("{} KB", i * 157 + 260),
                14,
                0x475569,
            );
        }
        doc
    }

    #[test]
    fn long_image_preserves_first_page_annotations() {
        let mut e = sample();
        let bar = bars(&e).0;
        e.motion(pt(bar.l + 473, bar.t + 20));
        assert_eq!(e.press(), Some(Action::Scroll));
        assert_eq!(e.key(VK_L), Some(Action::Scroll));
        let mut initial = unsafe { e.output().unwrap() };
        let mut raw = Surface::new(840, 520).unwrap();
        assert!(raw.copy(&mut e.source, e.state.sel, 0, 0));
        let doc = Stitcher::new(840, raw.pixels()).unwrap();
        let mut result = unsafe { compose(&mut e, doc).unwrap() };
        assert!(initial.pixels() == result.pixels());
        assert_eq!(e.state.history.marks.len(), 4);
    }

    unsafe fn snapshot(hwnd: HWND, e: &mut Editor, name: &str) {
        show(hwnd, e);
        let mut shot = Surface::new(e.frame.w, e.frame.h).unwrap();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
        assert_ne!(
            SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize),
            0
        );
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        assert!(shot.pixels() == e.frame.pixels());
        shot.encode(
            std::fs::File::create(format!("../../target/capture-scroll-{name}-client.png"))
                .unwrap(),
        )
        .unwrap();
    }

    #[test]
    #[ignore]
    fn stitch_scroll() {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut e = sample();
            let hwnd = window(&mut e).unwrap();
            let bar = bars(&e).0;
            e.motion(pt(bar.l + 473, bar.t + 20));
            assert_eq!(e.cursor_kind(), cursor::Kind::Scroll);
            assert!(e.render(true));
            snapshot(hwnd, &mut e, "button");
            assert_eq!(e.press(), Some(Action::Scroll));
            e.state.history = History::default();
            let mut long = page(840, 1640);
            let len = 840 * 520;
            let pixels = long.pixels();
            let mut doc = Stitcher::new(840, &pixels[..len]).unwrap();
            for y in [300, 600, 900, 1120] {
                assert!(matches!(
                    doc.push(&pixels[y * 840..y * 840 + len]),
                    Update::Added(_)
                ));
            }
            assert!(doc.pixels() == pixels);
            let mut image = compose(&mut e, doc).unwrap();
            assert!(image.pixels() == pixels);
            image
                .encode(std::fs::File::create("../../target/scroll-example.png").unwrap())
                .unwrap();
            e.frame.pixels().copy_from_slice(&e.dim);
            assert!(e.frame.copy(&mut image, area(0, 1120, 840, 520), 280, 226));
            status(&mut e, Phase::Auto, 5, 1640);
            snapshot(hwnd, &mut e, "progress");
            let mut view = preview::Preview::new(&e, &image);
            view.render(&mut e, &image);
            snapshot(hwnd, &mut e, "preview");
            view.scroll(3000);
            view.render(&mut e, &image);
            snapshot(hwnd, &mut e, "end");
            DestroyWindow(hwnd);
        }
    }

    struct Page {
        image: Surface,
        y: i32,
        first_wheel: Option<(i32, i32)>,
        wheel_step: i32,
        reversed: bool,
        thumb: bool,
    }
    unsafe extern "system" fn page_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let page = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Page;
        if !page.is_null() && matches!(msg, WM_MOUSEWHEEL | WM_PAINT) {
            let page = &mut *page;
            if msg == WM_MOUSEWHEEL {
                page.first_wheel
                    .get_or_insert((l as i16 as i32, (l >> 16) as i16 as i32));
                let delta = (w >> 16) as i16 as i32;
                page.reversed |= delta > 0;
                page.y = (page.y - page.wheel_step * delta / 120).clamp(0, 400);
            }
            let dc = GetDC(hwnd);
            BitBlt(dc, 0, 0, 640, 320, page.image.dc, 0, page.y, SRCCOPY);
            if page.thumb {
                let top = 17 + page.y * 150 / 400;
                let brush = CreateSolidBrush(0x858585);
                FillRect(
                    dc,
                    &RECT {
                        left: 631,
                        right: 633,
                        top,
                        bottom: top + 136,
                    },
                    brush,
                );
                DeleteObject(brush);
            }
            ReleaseDC(hwnd, dc);
            ValidateRect(hwnd, null());
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }

    #[test]
    #[ignore]
    fn live_scroll_window() {
        check_scroll(121, false);
    }

    #[test]
    #[ignore]
    fn live_scroll_overshoot() {
        check_scroll(360, false);
    }

    #[test]
    #[ignore]
    fn live_scroll_moving_thumb() {
        check_scroll(121, true);
    }

    fn check_scroll(wheel_step: i32, thumb: bool) {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut page = Page {
                image: page(640, 720),
                y: 0,
                first_wheel: None,
                wheel_step,
                reversed: false,
                thumb,
            };
            if thumb {
                for row in page.image.pixels().as_chunks_mut::<640>().0 {
                    row[623] = 0xaaaaaa;
                    row[624..].fill(0xf0f0f0);
                }
            }
            // Keep the synthetic pair small and non-activating. A normal
            // capture window would take keyboard focus from the user's app.
            let mut e =
                Editor::create(pt(90, 110), Surface::new(660, 400).unwrap(), vec![]).unwrap();
            e.state.sel = area(10, 10, 640, 320);
            let instance = GetModuleHandleW(null());
            let name = windows_sys::w!("PossuScrollFixture");
            let class = WNDCLASSW {
                lpfnWndProc: Some(page_proc),
                hInstance: instance,
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let backing = CreateWindowExW(
                style,
                name,
                name,
                WS_POPUP,
                100,
                120,
                640,
                320,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!backing.is_null());
            SetWindowLongPtrW(backing, GWLP_USERDATA, (&raw mut page) as isize);
            e.windows = vec![(backing, e.state.sel)];
            ShowWindow(backing, SW_SHOWNOACTIVATE);
            UpdateWindow(backing);
            let hwnd = CreateWindowExW(
                style,
                name,
                name,
                WS_POPUP,
                e.origin.x,
                e.origin.y,
                e.frame.w,
                e.frame.h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!hwnd.is_null());
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
            SetTimer(hwnd, 9090, 8500, None);
            e.state.chosen = true;
            if thumb {
                let bar = bars(&e).0;
                e.motion(pt(bar.l + 473, bar.t + 20));
                assert_eq!(e.press(), Some(Action::Scroll));
            } else {
                assert_eq!(e.key(VK_L), Some(Action::Scroll));
            }
            let doc = collect_frames(hwnd, &mut e, &mut cursor::Cursors::new(hwnd))
                .unwrap()
                .unwrap();
            assert_eq!(page.first_wheel, Some((420, 280)));
            KillTimer(hwnd, 9090);
            assert_eq!(page.y, 400);
            assert_eq!(page.reversed, wheel_step > 320);
            assert_eq!(doc.height(), 720);
            assert!(
                doc.pixels()
                    .iter()
                    .zip(page.image.pixels())
                    .all(|(a, b)| (a ^ *b) & 0xffffff == 0)
            );
            DestroyWindow(hwnd);
            DestroyWindow(backing);
            // Saving the verified synthetic document also exercises the real PNG encoder.
            if let Some(dir) = std::env::var_os("POSSU_SCROLL_PROOF") {
                let dir = std::path::PathBuf::from(dir);
                let mut output = Surface::new(640, 720).unwrap();
                output.pixels().copy_from_slice(doc.pixels());
                output
                    .encode(std::fs::File::create(dir.join("stitched.png")).unwrap())
                    .unwrap();
                page.image
                    .encode(std::fs::File::create(dir.join("reference.png")).unwrap())
                    .unwrap();
            }
        }
    }
}
