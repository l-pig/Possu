//! A modal operation on the capture window. The frozen editor and its undo
//! stack remain untouched until a long image has actually been exported.
use super::*;
use possu_capture::{
    raster,
    scroll::{Stitcher, Target, Update},
};
use possu_core::brand::{BRAND, ON_BRAND};
mod preview;
mod wheel;

const TIMER: usize = 90;
pub(super) enum Exit {
    Back,
    Done,
    Pin(Surface),
}

fn show(window: &ToolWindow, e: &Editor) {
    window.present(e.frame.rgb(), (e.frame.w, e.frame.h));
}

fn grab(image: &mut Surface, region: &Region) -> bool {
    backend::sync_desktop() && region.read(image)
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
    let mut out = Surface::software(a.w(), doc.height() as i32)?;
    out.pixels().copy_from_slice(doc.pixels());
    drop(doc);
    let first = area(0, 0, a.w(), a.h());
    if !e.frame.copy(&mut out, first, a.l, a.t) {
        return None;
    }
    draw::annotations(&mut e.frame, a, &e.state.history, None, None, None);
    out.copy(&mut e.frame, a, 0, 0).then_some(out)
}

pub(super) unsafe fn run(window: &ToolWindow, e: &mut Editor) -> Exit {
    let a = e.state.sel;
    if a.w() < 16 || a.h() < 32 {
        alert("长截图选区至少需要 16 × 32 像素。");
        return Exit::Back;
    }
    let capture = collect_frames(window, e);
    window.cursor(cursor::for_kind(e, cursor::Kind::Pointer));
    match capture {
        Ok(Collected::Image(doc)) => match compose(e, doc) {
            Some(image) => preview::run(window, e, image),
            None => {
                alert("无法生成长图，请缩小选区或减少滚动长度。");
                Exit::Back
            }
        },
        Ok(Collected::DisplayChanged) => Exit::Back,
        Ok(Collected::Closed) => Exit::Done,
        Err(reason) => {
            alert(reason);
            Exit::Back
        }
    }
}

enum Collected {
    Image(Stitcher),
    DisplayChanged,
    Closed,
}

fn collect_frames(window: &ToolWindow, e: &mut Editor) -> Result<Collected, &'static str> {
    let hwnd = window.raw();
    let a = e.state.sel;
    let center = pt(a.l + a.w() / 2, a.t + a.h() / 2);
    let origin = screen_point(pt(a.l, a.t), e.origin);
    let region = Desktop::open()
        .and_then(|d| d.region(area(origin.x, origin.y, a.w(), a.h())))
        .ok_or("无法读取滚动窗口。")?;
    let mut image = Surface::software(a.w(), a.h()).ok_or("选区过大，无法抓取。")?;
    let bar = status_area(e);
    let overlap = bar.t < a.b && bar.b > a.t && bar.l < a.r && bar.r > a.l;
    let hole = backend::Opening::new(window, e.state.bounds, a).map_err(|_| "无法透出选区。")?;
    // Replace the editor chrome immediately, before waiting for the first
    // desktop read. The open region clips any overlapping part of the bar.
    let mut frames = 1;
    let mut phase = Phase::Auto;
    e.frame.pixels().copy_from_slice(&e.dim);
    let mut buttons = status(e, phase, frames, a.h() as usize);
    show(window, e);
    if !grab(&mut image, &region) {
        return Err("无法读取滚动窗口。");
    }
    let hit = backend::hit_at(center, e.origin);
    let target = Target::select(center, hit, e.windows.iter().map(|window| window.id()))
        .ok_or("未找到滚动窗口，请将选区中心对准页面正文。")?;
    #[cfg(test)]
    assert_eq!(
        hit.unwrap().pane,
        e.windows[0].id(),
        "only drive the synthetic scroll fixture"
    );
    let on_target = |origin| target.matches(center, backend::hit_at(center, origin));
    // A shell-launched topmost tool window may be visible before Windows
    // grants it foreground activation. Stop if the user switches away.
    let mut foreground = crate::clipboard::foreground().ok_or("无法确认前台窗口。")?;
    let mut doc = Stitcher::new(a.w() as usize, image.pixels()).ok_or("选区超出长截图容量。")?;
    let mut still = 0;
    let mut misses = 0;
    let mut step = 120i16;
    // Only reverse wheel input we sent ourselves. A manual gesture always
    // owns the viewport, even when the last two captures failed to align.
    let mut reversible = 0i16;
    let mut pending = Some(-step);
    // Leave the opening interactive. Native wheel routing now handles
    // manual scrolling, so observed input must never be replayed.
    let mut wheel = wheel::Wheel::new();
    wheel.request(e.origin);
    if overlap {
        if !hole.expose(Some(bar)) {
            return Err("无法显示长截图控制栏。");
        }
        show(window, e);
    }
    let _timer = window.timer(TIMER, 360);
    #[cfg(test)]
    let started = std::time::Instant::now();
    while let Some(event) = window.event() {
        #[cfg(test)]
        assert!(
            started.elapsed().as_secs() < 9,
            "scroll timeout, auto={}, focus={}",
            phase == Phase::Auto,
            window.window().has_focus()
        );
        let mut key = None;
        match event {
            Event::Close | Event::Cancel => break,
            Event::DisplayChanged => return Ok(Collected::DisplayChanged),
            Event::Paint => {
                show(window, e);
                continue;
            }
            Event::Key {
                key: k,
                repeat: false,
                ..
            } => key = Some(k),
            Event::Move(p) => {
                window.cursor(cursor::for_kind(
                    e,
                    if a.contains(p) && !bar.contains(p) {
                        cursor::Kind::Scroll
                    } else {
                        cursor::Kind::Pointer
                    },
                ));
                continue;
            }
            Event::Press(p) => {
                let Some(i) = buttons.iter().position(|b| b.contains(p)) else {
                    continue;
                };
                key = Some([Key::Space, Key::Enter, Key::Escape][i]);
            }
            Event::Wheel { .. } if phase == Phase::Auto => {
                // Inactive-window scrolling may be disabled. If a wheel
                // event lands on us, do not inject another event in response.
                phase = Phase::Manual;
                pending = None;
                reversible = 0;
            }
            Event::Timer(TIMER) if phase != Phase::Limit => {
                if phase == Phase::Paused {
                    continue;
                }
                if overlap && !hole.expose(None) {
                    return Ok(Collected::Image(doc));
                }
                let same = on_target(e.origin);
                let Some(current) = crate::clipboard::foreground() else {
                    return Ok(Collected::Image(doc));
                };
                if current.0 == hwnd as usize as u64 && current.1 == std::process::id() {
                    foreground = current;
                }
                if !same || current != foreground || !grab(&mut image, &region) {
                    return Ok(Collected::Image(doc));
                }
                if phase == Phase::Auto {
                    wheel.arm(e, bar, window, target);
                }
                if phase == Phase::Auto && !wheel.ready(e, bar, window) {
                    phase = Phase::Manual;
                    pending = None;
                    reversible = 0;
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
                                    return Ok(Collected::Image(doc));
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
                    // Recheck after matching, which can take a whole frame.
                    if foreground != (hwnd as usize as u64, std::process::id())
                        || crate::clipboard::foreground() != Some(foreground)
                        || !on_target(e.origin)
                        || !wheel.ready(e, bar, window)
                        || !wheel.send(delta)
                    {
                        phase = Phase::Manual;
                    } else if phase == Phase::Auto && delta < 0 {
                        misses = 0;
                        reversible = -delta;
                    }
                }
                if overlap && !hole.expose(Some(bar)) {
                    return Ok(Collected::Image(doc));
                }
            }
            _ => continue,
        }
        match key {
            Some(Key::Escape) => break,
            Some(Key::Enter) => {
                // Enter may arrive between a wheel event and the next timer.
                // Try that final viewport, never discard an accepted frame.
                if phase != Phase::Limit
                    && (!overlap || hole.expose(None))
                    && on_target(e.origin)
                    && crate::clipboard::foreground() == Some(foreground)
                    && grab(&mut image, &region)
                {
                    doc.push(image.pixels());
                }
                return Ok(Collected::Image(doc));
            }
            Some(Key::Space) if phase != Phase::Limit => {
                pending = None;
                if phase == Phase::Auto {
                    phase = Phase::Paused;
                } else {
                    wheel.request(e.origin);
                    phase = Phase::Auto;
                    pending = Some(-step);
                    reversible = 0;
                    still = 0;
                    misses = 0;
                }
            }
            _ => {}
        }
        buttons = status(e, phase, frames, doc.height());
        show(window, e);
    }
    Ok(Collected::Closed)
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
        assert_eq!(e.key(KeyCode::KeyL), Some(Action::Scroll));
        let mut initial = e.output().unwrap();
        let mut raw = Surface::new(840, 520).unwrap();
        assert!(raw.copy(&mut e.source, e.state.sel, 0, 0));
        let doc = Stitcher::new(840, raw.pixels()).unwrap();
        let mut result = unsafe { compose(&mut e, doc).unwrap() };
        assert!(initial.pixels() == result.pixels());
        assert_eq!(e.state.history.marks.len(), 4);
    }

    unsafe fn snapshot(window: &ToolWindow, e: &mut Editor, name: &str) {
        show(window, e);
        let mut shot = backend::snapshot(window.raw(), e.frame.w, e.frame.h);
        shot.encode(
            std::fs::File::create(format!("../../target/capture-scroll-{name}-client.png"))
                .unwrap(),
        )
        .unwrap();
    }

    unsafe fn queue_cancel(hwnd: HWND, button: Option<Area>) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
        if let Some(b) = button {
            let xy = (((b.t + b.h() / 2) << 16) | (b.l + b.w() / 2)) as isize;
            for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                assert_ne!(PostMessageW(hwnd, msg, 0, xy), 0);
            }
        } else {
            assert_ne!(
                PostMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0x10001),
                0
            );
            assert_ne!(
                PostMessageW(hwnd, WM_KEYUP, VK_ESCAPE as usize, 0xc0010001),
                0
            );
        }
    }

    unsafe fn start_from_editor(e: &mut Editor, click: bool) -> ToolWindow {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_L;
        crate::native::tests::start_from_editor(e, 473, (!click).then_some((VK_L, 0x260001)))
    }

    #[test]
    #[ignore]
    fn stitch_scroll() {
        unsafe {
            possu_capture::overlay::initialize(session::configure_loop).unwrap();
            let mut e = sample();
            let hwnd_owner = start_from_editor(&mut e, true);
            let hwnd = &hwnd_owner;
            let bar = bars(&e).0;
            e.motion(pt(bar.l + 473, bar.t + 20));
            assert_eq!(e.cursor_kind(), cursor::Kind::Scroll);
            assert!(e.render(true));
            snapshot(hwnd, &mut e, "button");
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
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_END, VK_F3};
            // Exercise navigation, wheel, and pin through the live modal queue.
            for (msg, key, bits) in [
                (WM_KEYDOWN, VK_END as usize, 0x14f0001),
                (WM_MOUSEWHEEL, 120 << 16, 0),
                (WM_KEYDOWN, VK_F3 as usize, 0x3d0001),
            ] {
                assert_ne!(PostMessageW(hwnd.raw(), msg, key, bits), 0);
            }
            let Exit::Pin(pinned) = preview::run(hwnd, &mut e, image) else {
                panic!("pin was not dispatched")
            };
            assert_eq!((pinned.w, pinned.h), (840, 1640));
            for button in [None, Some(view.buttons[2])] {
                queue_cancel(hwnd.raw(), button);
                let image = Surface::software(840, 1640).unwrap();
                assert!(matches!(preview::run(hwnd, &mut e, image), Exit::Done));
            }
            drop(hwnd_owner);
        }
    }

    struct Page {
        image: Surface,
        y: i32,
        wheel_step: i32,
        reversed: bool,
        thumb: bool,
        leave: bool,
        received: usize,
    }
    unsafe extern "system" fn page_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let page = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Page;
        if !page.is_null() && matches!(msg, WM_PAINT | WM_MOUSEWHEEL) {
            let page = &mut *page;
            if msg == WM_MOUSEWHEEL {
                let delta = (w >> 16) as i16 as i32;
                page.received += 1;
                if page.leave
                    && page.received == 1
                    && winput::Mouse::position().ok()
                        == Some((l as i16 as i32, (l >> 16) as i16 as i32))
                {
                    // Still on the synthetic overlay, five pixels outside the aperture.
                    let _ = winput::Mouse::set_position(95, 280);
                }
                page.reversed |= delta > 0;
                page.y = (page.y - page.wheel_step * delta / 120).clamp(0, 400);
            }
            let dc = GetDC(hwnd);
            BitBlt(dc, 0, 0, 640, 320, page.image.dc(), 0, page.y, SRCCOPY);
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
    #[ignore = "isolated Windows desktop, two sibling panes and a covering window"]
    fn live_target_panes() {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        unsafe {
            let create = |parent: HWND, x| {
                let child = !parent.is_null();
                let hwnd = CreateWindowExW(
                    if child {
                        0
                    } else {
                        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
                    },
                    windows_sys::w!("BUTTON"),
                    null(),
                    if child { WS_CHILD } else { WS_POPUP },
                    x,
                    if child { 0 } else { 120 },
                    if child { 160 } else { 320 },
                    160,
                    parent,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                assert!(!hwnd.is_null());
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                hwnd
            };
            let root = create(null_mut(), 100);
            let left = create(root, 0);
            let right = create(root, 160);
            let p = pt(80, 80);
            let q = pt(240, 80);
            let hit = |point| backend::hit_at(point, pt(100, 120));
            let target = Target::select(p, hit(p), std::iter::once(root as usize)).unwrap();
            assert_eq!(hit(p).unwrap().pane, left as usize);
            assert_eq!(hit(q).unwrap().pane, right as usize);
            let resumed = target.anchor(q, hit(q)).unwrap();
            assert!(resumed.matches(q, hit(q)));
            let cover = create(null_mut(), 100);
            assert!(!target.matches(p, hit(p)));
            assert!(!resumed.matches(q, hit(q)));
            assert!(target.anchor(q, hit(q)).is_none());
            DestroyWindow(cover);
            assert!(target.matches(p, hit(p)));
            DestroyWindow(right);
            assert!(!resumed.matches(q, hit(q)));
            DestroyWindow(root);
        }
    }

    #[test]
    #[ignore]
    fn live_scroll_window() {
        check_scroll(121, false, false);
    }

    #[test]
    #[ignore]
    fn live_scroll_overshoot() {
        check_scroll(360, false, false);
    }

    #[test]
    #[ignore]
    fn live_scroll_moving_thumb() {
        check_scroll(121, true, false);
    }

    #[test]
    #[ignore = "uses the real mouse over a synthetic scroll page"]
    fn live_scroll_leave() {
        check_scroll(121, false, true);
    }

    // Only restore a cursor the test moved. Never chase a user gesture.
    struct RestoreCursor((i32, i32), bool);
    impl Drop for RestoreCursor {
        fn drop(&mut self) {
            let end = winput::Mouse::position().ok();
            if end == Some((420, 280)) || self.1 && end == Some((95, 280)) {
                let _ = winput::Mouse::set_position(self.0.0, self.0.1);
            }
        }
    }
    fn check_scroll(wheel_step: i32, thumb: bool, leave: bool) {
        unsafe {
            possu_capture::overlay::initialize(session::configure_loop).unwrap();
            let _restore = RestoreCursor(winput::Mouse::position().unwrap(), leave);
            let mut page = Page {
                leave,
                received: 0,
                image: page(640, 720),
                y: 0,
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
            // A synthetic page below the real scroll overlay receives all wheel input.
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
            e.windows = vec![SnapWindow::new(backing as usize, e.state.sel)];
            ShowWindow(backing, SW_SHOWNOACTIVATE);
            UpdateWindow(backing);
            e.state.chosen = true;
            let window = start_from_editor(&mut e, thumb);
            assert_eq!(e.state.sel, area(10, 10, 640, 320));
            if !thumb && !leave && wheel_step == 121 {
                let cancel = status(&mut e, Phase::Auto, 1, 320)[2];
                for button in [None, Some(cancel)] {
                    queue_cancel(window.raw(), button);
                    assert!(matches!(run(&window, &mut e), Exit::Done));
                    assert_eq!(page.received, 0);
                }
            }
            let id = window.raw() as usize;
            let finish = leave.then(|| {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1900));
                    let mut pid = 0;
                    GetWindowThreadProcessId(id as HWND, &mut pid);
                    if pid == std::process::id() {
                        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
                        PostMessageW(id as HWND, WM_KEYDOWN, VK_RETURN as usize, 0x1c0001);
                    }
                })
            });
            let Collected::Image(doc) = collect_frames(&window, &mut e).unwrap() else {
                panic!("no scroll result")
            };

            if let Some(finish) = finish {
                finish.join().unwrap();
                assert_eq!(page.received, 1);
                assert_eq!(page.y, 121);
                assert_eq!(doc.height(), 441);
                drop(window);
                DestroyWindow(backing);
                return;
            }
            assert_eq!(page.y, 400);
            assert_eq!(page.reversed, wheel_step > 320);
            assert_eq!(doc.height(), 720);
            assert!(
                doc.pixels()
                    .iter()
                    .zip(page.image.pixels())
                    .all(|(a, b)| (a ^ *b) & 0xffffff == 0)
            );
            drop(window);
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
