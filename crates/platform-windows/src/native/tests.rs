use super::*;
use possu_capture::overlay::{Button, Client, Input};
use session::Session;

pub(super) unsafe fn start_from_editor(
    e: &mut Editor,
    x: i32,
    shortcut: Option<(u16, isize)>,
) -> ToolWindow {
    use possu_capture::overlay;
    use std::{thread, time::Duration};
    let sel = e.state.sel;
    let bar = bars(e).0;
    let point = pt(bar.l + x, bar.t + 20);
    let driver = thread::spawn(move || {
        for _ in 0..100 {
            thread::sleep(Duration::from_millis(30));
            let h = FindWindowW(null(), CAPTURE_TITLE);
            let mut pid = 0;
            if h.is_null()
                || IsWindowVisible(h) == 0
                || GetWindowThreadProcessId(h, &mut pid) == 0
                || pid != std::process::id()
            {
                continue;
            }
            if let Some((key, scan)) = shortcut {
                assert_ne!(PostMessageW(h, WM_KEYDOWN, key as usize, scan), 0);
            } else {
                let bits = ((point.y << 16) | point.x) as isize;
                for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    assert_ne!(PostMessageW(h, msg, 0, bits), 0);
                }
            }
            return h as usize;
        }
        panic!("editor did not appear")
    });
    let bounds = area(e.origin.x, e.origin.y, e.frame.w, e.frame.h);
    let mut session = session::Session::new(e);
    let owner = overlay::run(&mut session, bounds, point, session::configure_loop)
        .unwrap()
        .expect("screen tool did not take over");
    drop(session);
    assert_eq!(driver.join().unwrap(), owner.raw() as usize);
    assert_ne!(IsWindowVisible(owner.raw()), 0);
    assert_eq!(e.state.sel, sel);
    owner
}

pub(super) fn sample() -> Editor {
    unsafe {
        let mut src = Surface::new(1280, 1024).unwrap();
        src.pixels().fill(0xf8fafc);
        let dc = src.dc();
        let panel = |a, c| shape(dc, a, 12, 0xe2e8f0, 1, Some(c));
        // Keep the simulated external application identical across typography changes.
        // Only the editor drawn over this source uses Possu's bundled UI fonts.
        let source_label = |a, s: &str, n, color| {
            let font = create_font(n, 500, windows_sys::w!("Microsoft YaHei UI"));
            label_with_font(dc, a, s, font, color);
            DeleteObject(font);
        };
        let label = |a, s: &str, n| source_label(a, s, n, 0x0f172a);
        panel(area(50, 60, 1180, 900), 0xffffff);
        label(
            area(70, 70, 420, 40),
            "Possu Cloud Console — API 网关配置",
            18,
        );
        for (i, s) in ["概览面板", "API 密钥与配额", "Webhook 回调", "实时日志"]
            .iter()
            .enumerate()
        {
            label(area(56, 190 + i as i32 * 55, 180, 36), s, 15);
        }
        label(area(246, 138, 340, 54), "API 网关与密钥管理", 24);
        panel(area(280, 226, 840, 520), 0xf8fafc);
        label(area(305, 242, 350, 48), "生产环境网关节点 (cn-east-1)", 21);
        panel(area(944, 245, 134, 40), 0x2563eb);
        source_label(area(944, 245, 134, 40), "轮换密钥", 15, 0xffffff);
        for (i, (title, value)) in [
            ("今日请求量", "1,284,096"),
            ("平均响应延迟 (P95)", "18.4 ms"),
            ("错误率 (5xx)", "0.02%"),
        ]
        .iter()
        .enumerate()
        {
            let x = 310 + i as i32 * 264;
            panel(area(x, 335, 248, 146), 0xffffff);
            label(area(x, 349, 248, 32), title, 15);
            label(area(x, 392, 248, 48), value, 30);
        }
        panel(area(310, 504, 776, 210), 0xffffff);
        label(area(315, 516, 300, 40), "访问凭证与管理员联系信息", 18);
        label(area(340, 576, 178, 40), "Secret API Key", 16);
        label(area(532, 576, 376, 40), "DEMO-1234-FAKE-KEY-7890", 22);
        label(area(340, 636, 178, 40), "运维负责人邮箱", 16);
        label(area(532, 636, 376, 40), "example@example.invalid", 18);
        let mut e = Editor::create(
            pt(0, 0),
            src,
            vec![SnapWindow::new(0, area(50, 60, 1180, 900))],
        )
        .unwrap();
        e.motion(pt(280, 226));
        e.press();
        e.motion(pt(1120, 746));
        e.release();
        for (t, p, q) in [
            (Tool::Rect, pt(325, 352), pt(540, 462)),
            (Tool::Arrow, pt(823, 323), pt(937, 270)),
            (Tool::Mosaic, pt(543, 566), pt(905, 627)),
            (Tool::Number, pt(306, 326), pt(306, 326)),
        ] {
            e.state.tool = Some(t);
            e.motion(p);
            e.press();
            e.motion(q);
            e.release();
        }
        e.state.tool = Some(Tool::Rect);
        e.render(true);
        e
    }
}
#[test]
fn crop_and_export() {
    let mut e = sample();
    assert_eq!(e.state.history.marks.len(), 4);
    let mut image = e.output().unwrap();
    assert_eq!((image.w, image.h), (840, 520));
    let mut encoded = vec![];
    image.encode(&mut encoded).unwrap();
    assert_eq!(&encoded[..8], b"\x89PNG\r\n\x1a\n");
    for (x, y) in [(0, 0), (839, 0), (839, 519), (0, 519), (655, 347)] {
        assert_eq!(
            image.pixels()[y * 840 + x],
            e.source.pixels()[(y + 226) * 1280 + x + 280]
        );
    }
    assert_ne!(image.pixels()[126 * 840 + 88] & 0xffffff, 0xffffff);
    e.state.history.undo();
    e.state.history.undo();
    let mut clear = e.output().unwrap();
    assert_ne!(
        image.pixels()[355 * 840..390 * 840],
        clear.pixels()[355 * 840..390 * 840]
    );
}
#[test]
fn physical_shortcuts_do_not_depend_on_virtual_key_numbers() {
    use KeyCode::*;
    let mut e = sample();
    e.state.selected = None;
    assert_eq!(e.key(NumpadEnter), Some(Action::Copy));
    assert_eq!(e.key(F3), Some(Action::Pin));
    e.ctrl = true;
    for (key, action) in [
        (KeyZ, Action::Undo),
        (KeyY, Action::Redo),
        (KeyC, Action::Copy),
        (KeyS, Action::Save),
        (KeyT, Action::Pin),
    ] {
        assert_eq!(e.key(key), Some(action));
    }
    e.ctrl = false;
    e.begin_edit(false);
    for key in [KeyA, KeyB, Numpad2, Numpad3, Digit4, Digit5] {
        e.key(key);
    }
    assert_eq!(e.state.edit.as_ref().unwrap().value(), Some(0xab2345));
    e.key(NumpadEnter);
    assert!(e.state.edit.is_none());
    let original = e.show_pointer;
    let mut session = Session::new(&mut e);
    assert!(session.input(Input::Shortcut));
    assert_ne!(e.show_pointer, original);
}

#[test]
fn editor_actions() {
    let mut e = sample();
    let bar = bars(&e).0;
    for i in 0..TOOLS.len() as i32 {
        e.state.tool = None;
        e.motion(pt(bar.l + 83 + 36 * i, bar.t + 20));
        e.press();
        assert_eq!(e.state.tool, Some(TOOLS[i as usize]));
    }
    e.state.tool = Some(Tool::Pen);
    let opts = bars(&e).1;
    e.motion(pt(opts.l + 270, opts.t + 12));
    e.press();
    assert_eq!(e.state.ink.width, 6);
    e.state.tool = Some(Tool::Text);
    e.motion(pt(600, 500));
    e.press();
    for u in "文字🚀".encode_utf16() {
        e.state.character(u)
    }
    e.state.finish();
    assert_eq!(e.state.history.marks.last().unwrap().text, "文字🚀");
    e.motion(pt(bar.r - 10, bar.t + 16));
    assert_eq!(e.press(), Some(Action::Copy));
    e.motion(pt(280, 226));
    e.press();
    e.motion(pt(-1, 10));
    e.release();
    assert_eq!(e.state.sel.l, 0);
}
#[test]
#[ignore = "opens a visible synthetic capture for visual-v3, without reading the desktop"]
fn fixture() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        e.state.tool = None;
        e.motion(pt(400, 400));
        e.press();
        e.release();
        let bar = bars(&e).0;
        e.motion(pt(bar.l + 70, bar.t + 16));
        e.render(true);
        hwnd_owner.present(e.frame.rgb(), (1280, 1024));
        let mut shot = Surface::new(1280, 1024).unwrap();
        let dc = GetDC(hwnd);
        assert_ne!(BitBlt(shot.dc(), 0, 0, 1280, 1024, dc, 0, 0, SRCCOPY), 0);
        ReleaseDC(hwnd, dc);
        shot.encode(std::fs::File::create("../../target/capture-test.png").unwrap())
            .unwrap();
        let _timer = hwnd_owner.timer(1, 3500);
        while let Some(event) = hwnd_owner.event() {
            match event {
                Event::Timer(1) | Event::Close => break,
                Event::Paint => hwnd_owner.present(e.frame.rgb(), (1280, 1024)),
                _ => {}
            }
        }
        let mut session = Session::new(&mut e);
        assert!(!session.input(Input::Key(KeyCode::F3, false)));
        let image = session.pinned.unwrap();
        assert_eq!((image.w, image.h), (840, 520));
        drop(hwnd_owner);
        pin(image, pt(280, 226));
    }
}

#[test]
fn move_delete_and_drag_toolbar() {
    let mut e = sample();
    e.state.tool = None;
    e.motion(pt(400, 400));
    e.press();
    e.motion(pt(420, 420));
    e.release();
    assert_eq!(e.state.selected, Some(0));
    assert_eq!(e.state.history.marks[0].start, pt(345, 372));
    e.motion(pt(560, 482));
    e.press();
    e.motion(pt(591, 502));
    e.release();
    assert_eq!(e.state.history.marks[0].end, pt(591, 502));
    e.state.delete_selected();
    assert_eq!(e.state.history.marks.len(), 3);
    e.state.history.undo();
    e.state.history.undo();
    e.state.history.undo();
    assert_eq!(e.state.history.marks[0].start, pt(325, 352));
    let mut first = e.output().unwrap();
    let bar = bars(&e).0;
    e.motion(pt(bar.l + 8, bar.t + 12));
    e.press();
    e.motion(pt(420, 200));
    e.release();
    assert_eq!(bars(&e).0.l, e.state.bounds.r - draw::BAR_WIDTH);
    e.render(true);
    let mut second = e.output().unwrap();
    assert!(first.pixels() == second.pixels());
}

/// Rebuild the background with scripts/visual/capture-scene.cjs first.
/// Only the underlying fictional application is loaded. All UI is native.
#[test]
#[ignore = "displays the 192 DPI Stitch scene in a real editor window"]
fn stitch_scene() {
    render_scene(false, None);
}
#[test]
#[ignore = "renders the custom color picker in a synthetic Windows editor"]
fn stitch_picker() {
    render_scene(true, None);
}
#[test]
#[ignore = "renders selected shapes in a synthetic Windows editor"]
fn stitch_shapes() {
    for tool in [Tool::Rect, Tool::Oval] {
        render_scene(false, Some(tool));
    }
}

#[test]
#[ignore = "opens the re-edited text scene in a Windows capture window"]
fn stitch_text() {
    render_scene(false, Some(Tool::Text));
}
#[test]
#[ignore = "shows a selected plain step in the synthetic Windows editor"]
fn stitch_plain() {
    render_scene(false, Some(Tool::Number));
}
fn render_scene(picker: bool, scene: Option<Tool>) {
    let shape = scene.filter(|t| t.is_shape());
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let file = std::fs::File::open(if picker {
            "../../target/capture-picker-scene.png"
        } else {
            "../../target/capture-scene.png"
        })
        .unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        let (w, h) = (info.width as i32, info.height as i32);
        assert_eq!((w, h), (if picker { 2592 } else { 2560 }, 2048));
        let mut src = Surface::new(w, h).unwrap();
        for (dst, c) in src
            .pixels()
            .iter_mut()
            .zip(rgb.chunks_exact(info.color_type.samples()))
        {
            *dst = u32::from_be_bytes([0, c[0], c[1], c[2]]);
        }
        let mut e = Editor::create(pt(0, 0), src, vec![]).unwrap();
        e.state.dpi = 192;
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        e.motion(pt(440, 504));
        e.press();
        e.motion(pt(2120, 1544));
        e.release();
        for (t, p, q) in [
            (shape.unwrap_or(Tool::Rect), pt(1018, 850), pt(1542, 1074)),
            (Tool::Arrow, pt(1664, 760), pt(1896, 628)),
            (Tool::Mosaic, pt(544, 1414), pt(928, 1446)),
            (Tool::Number, pt(1996, 746), pt(1996, 746)),
        ] {
            e.state.tool = Some(t);
            e.motion(p);
            e.press();
            e.motion(q);
            e.release();
        }
        e.state.history.marks[1].arrow = Arrow::OpenCurve;
        e.state.step_mode(scene != Some(Tool::Number));
        e.state.number_color = COLORS[0];
        let (badge, target) = (pt(1916, 1364), pt(1916, 1202));
        if scene == Some(Tool::Number) {
            drag_to(&mut e, target, badge);
        } else {
            drag_to(&mut e, badge, target);
        }
        e.state.tool = None;
        drag_to(&mut e, pt(1916, 1364), pt(1916, 1364));
        assert_eq!(e.state.selected, Some(4));
        let bar = bars(&e).0;
        assert_eq!(bar, area(348, 1648, 1772, 80));
        if picker {
            let opts = bars(&e).1;
            let button = pt(opts.r - e.state.px(19), opts.t + e.state.px(16));
            drag_to(&mut e, button, button);
            for k in [
                KeyCode::Digit2,
                KeyCode::Digit5,
                KeyCode::Digit6,
                KeyCode::Digit3,
                KeyCode::KeyE,
                KeyCode::KeyB,
            ] {
                e.key(k);
            }
            assert_eq!(e.state.history.marks[4].color, COLORS[1]);
        }
        if scene == Some(Tool::Number) {
            e.state.apply_property(false, COLORS[1]);
            e.motion(pt(1340, 1100));
        } else if scene == Some(Tool::Text) {
            e.state.apply_property(false, COLORS[1]);
            let start = pt(694, 1270);
            e.key(KeyCode::KeyT);
            drag_to(&mut e, start, start);
            enter_text(&mut e, "检查文字");
            e.key(KeyCode::Enter);
            e.key(KeyCode::KeyV);
            let inside = pt(start.x + 24, start.y + 20);
            drag_to(&mut e, inside, inside);
            assert_eq!(e.state.selected, Some(5));
            assert_eq!(e.key(KeyCode::Enter), None);
            assert!(e.state.typing());
            e.motion(pt(1340, 1100));
        } else if shape.is_some() {
            e.state.apply_property(false, COLORS[1]);
            let center = pt(1280, 962);
            drag_to(&mut e, center, center);
            assert_eq!(e.state.selected, Some(0));
            e.motion(pt(1340, 1100));
        } else {
            e.motion(pt(bar.l + 730, bar.t + 40));
        }
        assert!(e.render(true));
        hwnd_owner.present(e.frame.rgb(), (w, h));
        // Full native backing buffer is also available for smaller physical monitors.
        e.frame
            .encode(std::fs::File::create("../../target/capture-frame.png").unwrap())
            .unwrap();
        let mut shot = backend::snapshot(hwnd, w, h);
        assert!(shot.pixels() == e.frame.pixels());
        shot.encode(
            std::fs::File::create(if scene == Some(Tool::Number) {
                "../../target/capture-plain-client.png"
            } else if scene == Some(Tool::Text) {
                "../../target/capture-text-client.png"
            } else if shape == Some(Tool::Rect) {
                "../../target/capture-rect-client.png"
            } else if shape == Some(Tool::Oval) {
                "../../target/capture-oval-client.png"
            } else if picker {
                "../../target/capture-picker-client.png"
            } else {
                "../../target/capture-client.png"
            })
            .unwrap(),
        )
        .unwrap();
        if picker {
            e.key(KeyCode::Escape);
        }
        e.motion(pt(bar.l + 730, bar.t + 40));
        assert_eq!(e.press(), None);
        assert_eq!(e.state.tool, Some(Tool::Number));
        let image = e.output().unwrap();
        assert_eq!((image.w, image.h), (1680, 1040));
        drop(hwnd_owner);
    }
}

#[test]
fn scaled_hit_targets() {
    let mut e = sample();
    // Provide a monitor wide enough to hit the entire toolbar at 200%.
    let mut wide = Editor::create(pt(0, 0), Surface::new(1920, 1080).unwrap(), vec![]).unwrap();
    e.state.bounds = wide.state.bounds;
    wide.state = e.state;
    let mut e = wide;
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        let bar = bars(&e).0;
        for (i, x) in [77, 113, 149, 185, 221, 257, 293, 329, 365]
            .into_iter()
            .enumerate()
        {
            e.state.tool = None;
            e.motion(pt(bar.l + e.state.px(x), bar.t + e.state.px(20)));
            assert_eq!(e.press(), None);
            assert_eq!(e.state.tool, Some(TOOLS[i]));
        }
        e.motion(pt(bar.l + e.state.px(509), bar.t + e.state.px(20)));
        assert_eq!(e.press(), Some(Action::Record));
        assert_eq!(e.key(KeyCode::KeyG), Some(Action::Record));
        e.motion(pt(bar.l + e.state.px(545), bar.t + e.state.px(20)));
        assert_eq!(e.press(), Some(Action::Ocr));
        assert_eq!(e.key(KeyCode::KeyW), Some(Action::Ocr));
        for (i, x) in [591, 627, 674, 710, 746, 825].into_iter().enumerate() {
            e.motion(pt(bar.l + e.state.px(x), bar.t + e.state.px(20)));
            assert_eq!(e.press(), Some(ACTIONS[i]));
        }
        e.state.tool = Some(Tool::Rect);
        let options = bars(&e).1;
        for (i, x) in [119, 141, 163, 185, 207].into_iter().enumerate() {
            e.motion(pt(options.l + e.state.px(x), options.t + e.state.px(16)));
            e.press();
            assert_eq!(e.state.color, COLORS[i]);
        }
        e.state.tool = None;
        e.state.selected = Some(0);
        let popup = draw::quick(e.state.history.marks[0].bounds(), &e);
        e.motion(pt(popup.l + e.state.px(122), popup.t + e.state.px(16)));
        e.press();
        assert_eq!(e.state.history.marks.len(), 3);
        e.state.history.undo();
    }
}

fn drag_to(e: &mut Editor, from: Point, to: Point) {
    e.motion(from);
    assert_eq!(e.press(), None);
    e.motion(to);
    e.release();
}

#[test]
fn step_retarget_and_history() {
    let mut e = sample();
    e.state.tool = Some(Tool::Number);
    e.state.step_mode(true);
    let (p, q) = (pt(650, 440), pt(844, 379));
    drag_to(&mut e, p, q);
    assert_eq!(e.state.history.marks.len(), 5);
    assert!(e.state.history.marks[4].has_leader());
    e.key(KeyCode::KeyV);
    drag_to(&mut e, p, p);
    assert_eq!(e.state.selected, Some(4));
    let target = pt(810, 521);
    drag_to(&mut e, q, target);
    assert_eq!(e.state.history.marks[4].end, target);
    let anchor = e.state.history.marks[4].arrow_start();
    drag_to(&mut e, anchor, pt(anchor.x - 65, anchor.y + 21));
    assert_eq!(e.state.history.marks[4].start, pt(585, 461));
    assert_eq!(e.state.history.marks[4].end, target);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[4].start, p);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[4].end, q);
    e.state.history.redo();
    assert_eq!(e.state.history.marks[4].end, target);
    for (x, enabled) in [(28, false), (65, true)] {
        let opts = bars(&e).1;
        let at = pt(opts.l + x, opts.t + 15);
        drag_to(&mut e, at, at);
        assert_eq!(e.state.history.marks[4].has_leader(), enabled);
    }
    e.key(KeyCode::Backspace);
    assert_eq!(e.state.history.marks.len(), 4);
    e.state.history.undo();
    assert!(e.state.history.marks[4].has_leader());
}

#[test]
fn arrow_style_controls_and_exports() {
    let mut e = sample();
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        for tool in [Tool::Arrow, Tool::Number] {
            e.state.tool = Some(tool);
            if tool == Tool::Number {
                e.state.step_mode(true);
            }
            let mut outputs = vec![];
            for (i, style) in Arrow::STYLES.into_iter().enumerate() {
                let opts = bars(&e).1;
                let x = draw::option_width_extra(&e, tool) - 96 + 24 * i as i32;
                let at = pt(opts.l + e.state.px(x), opts.t + e.state.px(16));
                drag_to(&mut e, at, at);
                assert_eq!(e.state.arrow, style);
                drag_to(&mut e, pt(580, 350), pt(865, 386));
                let m = &e.state.history.marks[4];
                assert_eq!(m.arrow, style);
                assert!(m.hit(m.end));
                assert!(e.render(true));
                let mut image = e.output().unwrap();
                let pixels = image.pixels().to_vec();
                assert!(!outputs.contains(&pixels));
                outputs.push(pixels);
                e.state.history.undo();
            }
        }
    }
}

#[test]
fn short_step_avoids_controls_and_can_be_created_in_one_undo() {
    let mut e = sample();
    e.state.tool = Some(Tool::Number);
    let opts = bars(&e).1;
    let mode = pt(opts.l + 65, opts.t + 16);
    drag_to(&mut e, mode, mode);
    let p = pt(532, 403);
    drag_to(&mut e, p, p);
    assert!(e.state.history.marks[4].has_leader());
    e.state.history.undo();
    assert_eq!(e.state.history.marks.len(), 4);
    e.state.sel = e.state.bounds;
    for (p, q) in [
        (pt(1200, 980), pt(1200, 949)),
        (pt(38, 40), pt(65, 40)),
        (pt(621, 451), pt(621, 476)),
    ] {
        e.state.tool = Some(Tool::Number);
        e.state.selected = None;
        e.state.toolbar = Some(pt(190, 700));
        drag_to(&mut e, p, q);
        e.state.toolbar = None;
        e.state.tool = None;
        e.state.selected = Some(4);
        let m = &e.state.history.marks[4];
        assert_eq!(m.end, q);
        let popup = draw::quick(m.badge_bounds(), &e);
        let (bar, opts) = bars(&e);
        for r in [popup, bar, opts] {
            for point in [p, q, m.arrow_start()] {
                assert!(!r.contains(point), "{r:?} covers {point:?}");
            }
        }
        e.state.delete_selected();
    }
}

#[test]
fn selected_step_options_are_undoable() {
    let mut e = sample();
    e.state.tool = Some(Tool::Number);
    e.state.step_mode(true);
    let p = pt(665, 415);
    drag_to(&mut e, p, pt(795, 407));
    e.state.tool = None;
    drag_to(&mut e, p, p);
    let opts = bars(&e).1;
    for x in [174, 222 + 25, 222 + 163] {
        let at = pt(opts.l + x, opts.t + 16);
        drag_to(&mut e, at, at);
        if x == 247 {
            e.key(KeyCode::Digit6);
            e.key(KeyCode::Enter);
        }
    }
    let m = &e.state.history.marks[4];
    assert_eq!((m.arrow, m.width, m.color), (Arrow::Hollow, 6, COLORS[2]));
    let popup = draw::quick(m.badge_bounds(), &e);
    let cycle = pt(popup.l + 43, popup.t + 16);
    drag_to(&mut e, cycle, cycle);
    assert_eq!(e.state.history.marks[4].arrow, Arrow::Double);
    for _ in 0..4 {
        e.state.history.undo();
    }
    let m = &e.state.history.marks[4];
    assert_eq!((m.arrow, m.width, m.color), (Arrow::Solid, 2, COLORS[1]));
}

#[test]
fn coverage_respects_selection_and_preview_matches_export() {
    let mut frame = Surface::new(240, 180).unwrap();
    let sel = area(15, 10, 210, 160);
    for tool in [
        Tool::Pen,
        Tool::Highlighter,
        Tool::Rect,
        Tool::Oval,
        Tool::Arrow,
        Tool::Number,
    ] {
        let mut mark = Mark::new(tool, pt(17, 30), COLORS[1], 2);
        mark.extend(pt(226, 123));
        let mut history = History::default();
        frame.pixels().fill(0xffffff);
        draw::annotations(&mut frame, sel, &history, Some(&mark), None, None);
        let preview = frame.pixels().to_vec();
        let mut transitions = 0;
        for (i, pixel) in preview.iter().enumerate() {
            let p = pt(i as i32 % 240, i as i32 / 240);
            if !sel.contains(p) {
                assert_eq!(*pixel, 0xffffff);
            }
            // Exclude the glyph so text smoothing cannot satisfy the edge check.
            if (tool != Tool::Number || (29..32).contains(&p.x))
                && ![0xffffff, COLORS[1]].contains(&(pixel & 0xffffff))
            {
                transitions += 1;
            }
        }
        assert!(transitions > 2, "{tool:?} has no smoothed edge");
        history.commit(mark);
        frame.pixels().fill(0xffffff);
        draw::annotations(&mut frame, sel, &history, None, None, None);
        assert!(preview == frame.pixels());
    }
}

#[test]
fn palette_centers_are_exact_and_edges_are_smooth() {
    let mut e = sample();
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        assert!(e.render(true));
        let opts = bars(&e).1;
        for (i, x) in [119, 141, 163, 185, 207].into_iter().enumerate() {
            let x = opts.l + e.state.px(x);
            let y = opts.t + e.state.px(16);
            let r = e.state.px(8);
            let stride = e.frame.w;
            let pixels = e.frame.pixels();
            let read = |x: i32, y: i32| pixels[(y * stride + x) as usize] & 0xffffff;
            assert_eq!(read(x, y), COLORS[i]);
            let mut shades = std::collections::HashSet::new();
            for row in y - r..y + r {
                for col in x - r..x + r {
                    shades.insert(read(col, row));
                }
            }
            assert!(shades.len() > 5, "{dpi} DPI, swatch {i}");
        }
    }
}

#[test]
fn picker_preview_cancel_commit_undo() {
    let mut e = sample();
    e.state.tool = None;
    e.state.selected = Some(1);
    let opts = bars(&e).1;
    let p = pt(opts.r - 19, opts.t + 16);
    drag_to(&mut e, p, p);
    let panel = e.state.edit.as_ref().unwrap().panel;
    let hue = pt(panel.l + 37, panel.t + 166);
    drag_to(&mut e, hue, pt(hue.x + 60, hue.y));
    let sv = pt(panel.l + 85, panel.t + 60);
    drag_to(&mut e, sv, pt(sv.x + 50, sv.y + 10));
    assert_ne!(e.state.history.marks[1].color, COLORS[0]);
    assert_eq!(e.key(KeyCode::Escape), None);
    assert_eq!(e.state.history.marks[1].color, COLORS[0]);
    drag_to(&mut e, p, p);
    for k in [
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::KeyA,
        KeyCode::KeyD,
    ] {
        assert_eq!(e.key(k), None);
    }
    assert_eq!(e.state.history.marks[1].color, 0xbc23ad);
    let ok = pt(panel.l + 192, panel.t + 314);
    drag_to(&mut e, ok, ok);
    assert!(e.state.edit.is_none());
    e.state.history.undo();
    assert_eq!(e.state.history.marks[1].color, COLORS[0]);
    e.state.history.redo();
    assert_eq!(e.state.history.marks[1].color, 0xbc23ad);
}

#[test]
fn numeric_arrow_and_custom_color() {
    let mut e = sample();
    for tool in [Tool::Arrow, Tool::Number] {
        e.state.tool = Some(tool);
        if tool == Tool::Number {
            e.state.step_mode(true);
        }
        let a = e.size_box().unwrap();
        let at = pt(a.l + 12, a.t + 11);
        drag_to(&mut e, at, at);
        e.key(KeyCode::Digit1);
        e.key(KeyCode::Digit3);
        e.key(KeyCode::ArrowUp);
        assert_eq!(e.key(KeyCode::Enter), None);
        assert_eq!(e.state.arrow_width, 14);
        drag_to(&mut e, at, at);
        e.key(KeyCode::Digit9);
        e.key(KeyCode::Digit9);
        assert_eq!(e.state.arrow_width, 24);
        e.key(KeyCode::Escape);
        assert_eq!(e.state.arrow_width, 14);
        let opts = bars(&e).1;
        let p = pt(opts.r - 19, opts.t + 16);
        drag_to(&mut e, p, p);
        for k in [
            KeyCode::KeyA,
            KeyCode::KeyB,
            KeyCode::KeyC,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
        ] {
            e.key(k);
        }
        e.key(KeyCode::Enter);
        drag_to(&mut e, pt(555, 376), pt(892, 450));
        let mark = e.state.history.marks.last().unwrap();
        assert_eq!((mark.color, mark.width), (0xabc123, 14));
        assert!(e.render(true));
    }
}

#[test]
fn property_panel_near_edges_and_short_steps() {
    let mut e = sample();
    e.state.tool = Some(Tool::Number);
    e.state.step_mode(true);
    drag_to(&mut e, pt(665, 415), pt(688, 415));
    e.state.tool = None;
    e.state.selected = Some(4);
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        e.state.toolbar = Some(pt(1275, 1005));
        let size = e.size_box().unwrap();
        let step = pt(size.r - e.state.px(8), size.t + e.state.px(5));
        let before = e.state.property(true);
        drag_to(&mut e, step, step);
        assert_eq!(e.state.property(true), (before + 1).min(24));
        let input = pt(size.l + e.state.px(9), size.t + e.state.px(8));
        drag_to(&mut e, input, input);
        for k in [KeyCode::Digit2, KeyCode::Digit4, KeyCode::Tab] {
            e.key(k);
        }
        assert_eq!(e.state.property(true), 24);
        assert!(e.state.history.marks[4].has_leader());
        let opts = bars(&e).1;
        let button = pt(opts.r - e.state.px(19), opts.t + e.state.px(16));
        drag_to(&mut e, button, button);
        let edit = e.state.edit.as_ref().unwrap();
        let a = edit.panel;
        assert!(a.l >= 0 && a.t >= 0 && a.r <= 1280 && a.b <= 1024);
        assert!(!a.contains(button));
        assert!(e.render(true));
        e.key(KeyCode::Escape);
        e.state.apply_property(true, 1);
    }
}

#[test]
fn original_swatch_resets_preview_without_an_undo_entry() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        e.state.tool = None;
        e.state.selected = Some(1);
        e.begin_edit(false);
        let first = e.state.history.marks[1].color;
        for k in [
            KeyCode::Digit2,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit3,
            KeyCode::KeyE,
            KeyCode::KeyB,
        ] {
            e.key(k);
        }
        assert_eq!(e.state.history.marks[1].color, COLORS[1]);
        let edit = e.state.edit.as_ref().unwrap();
        let original = edit.original();
        let confirm = edit.confirm();
        let center = |a: Area| pt((a.l + a.r) / 2, (a.t + a.b) / 2);
        drag_to(&mut e, center(original), center(original));
        assert_eq!(e.state.history.marks[1].color, first);
        assert_eq!(e.state.edit.as_ref().unwrap().value(), Some(first));
        drag_to(&mut e, center(confirm), center(confirm));
        assert!(e.state.edit.is_none());
        e.state.history.undo();
        assert_eq!(e.state.history.marks.len(), 3);
    }
}

#[test]
fn picker_pixels_match_mouse_preview_at_fractional_dpi() {
    let mut e = sample();
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        e.state.tool = Some(Tool::Arrow);
        e.begin_edit(false);
        for k in [
            KeyCode::Digit2,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit3,
            KeyCode::KeyE,
            KeyCode::KeyB,
        ] {
            e.key(k);
        }
        let plane = e.state.edit.as_ref().unwrap().plane();
        for (x, y) in [(25, 33), (70, 82), (41, 51)] {
            let p = pt(plane.l + plane.w() * x / 100, plane.t + plane.h() * y / 100);
            assert!(e.render(true));
            let i = (p.y * e.frame.w + p.x) as usize;
            let pixel = e.frame.pixels()[i] & 0xffffff;
            drag_to(&mut e, p, p);
            assert_eq!(e.state.property(false), pixel, "DPI {dpi}, point {p:?}");
            assert_eq!(e.state.edit.as_ref().unwrap().value(), Some(pixel));
        }
        e.key(KeyCode::Escape);
    }
}

#[test]
fn step_controls_follow_their_dividers_at_each_scale() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        e.state.tool = Some(Tool::Number);
        e.state.step_mode(true);
        let p = pt(665, 510);
        drag_to(&mut e, p, pt(665, 360));
        e.state.tool = None;
        e.state.selected = Some(4);
        for (x, expected) in [(29, false), (103, false), (65, true)] {
            let opts = bars(&e).1;
            let click = pt(opts.l + e.state.px(x), opts.t + e.state.px(16));
            drag_to(&mut e, click, click);
            assert_eq!(e.state.history.marks[4].has_leader(), expected);
        }
        let popup = draw::quick(e.state.history.marks[4].badge_bounds(), &e);
        let main = e.size_box().unwrap();
        for (a, divider) in [(main, 50), (popup, 108)] {
            let x = a.l + e.state.px(divider);
            let y = (a.t + a.b) / 2;
            let input = pt(x - 1, y);
            drag_to(&mut e, input, input);
            assert!(
                e.state
                    .edit
                    .as_ref()
                    .is_some_and(|edit| edit.field == Field::Size)
            );
            for key in [KeyCode::Digit2, KeyCode::Digit3, KeyCode::Enter] {
                e.key(key);
            }
            for (row, expected) in [(y - 1, 24), (y, 23)] {
                let click = pt(x, row);
                drag_to(&mut e, click, click);
                assert_eq!(e.state.history.marks[4].width, expected);
                assert!(e.render(true));
            }
        }
        let m = &e.state.history.marks[4];
        let inside = pt(m.start.x, m.start.y - m.radius() + e.state.px(2));
        let color = m.color;
        let index = (inside.y * e.frame.w + inside.x) as usize;
        assert_eq!(e.frame.pixels()[index] & 0xffffff, color);
        assert!(e.render(false));
        assert_eq!(e.frame.pixels()[index] & 0xffffff, color);
    }
}

#[test]
fn shape_width_and_color_before_and_after_drawing() {
    for dpi in [96, 120, 144, 192] {
        for tool in [Tool::Rect, Tool::Oval] {
            let mut e = sample();
            e.state.dpi = dpi;
            e.state.tool = Some(tool);
            let field = e.size_box().unwrap();
            let input = pt(field.l + e.state.px(15), field.t + e.state.px(14));
            drag_to(&mut e, input, input);
            for k in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Enter] {
                e.key(k);
            }
            assert_eq!(
                (e.state.shape_width, e.state.arrow_width, e.state.width),
                (12, 2, 2)
            );
            drag_to(&mut e, pt(580, 395), pt(820, 555));
            assert_eq!(e.state.history.marks[4].width, 12);
            e.key(KeyCode::KeyV);
            let center = pt(700, 475);
            drag_to(&mut e, center, center);
            assert_eq!(e.state.selected, Some(4));
            let popup = draw::quick(e.state.history.marks[4].bounds(), &e);
            let step = pt(popup.l + e.state.px(83), popup.t + e.state.px(12));
            drag_to(&mut e, step, step);
            assert!(e.over_width_control());
            assert_eq!(e.state.property(true), 13);
            let input = pt(popup.l + e.state.px(52), popup.t + e.state.px(18));
            drag_to(&mut e, input, input);
            e.key(KeyCode::Digit9);
            e.key(KeyCode::Digit9);
            assert_eq!(e.state.property(true), 24);
            e.key(KeyCode::Escape);
            assert_eq!(e.state.property(true), 13);
            let color = pt(popup.l + e.state.px(18), popup.t + e.state.px(18));
            drag_to(&mut e, color, color);
            for k in [
                KeyCode::KeyA,
                KeyCode::KeyB,
                KeyCode::KeyC,
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
            ] {
                e.key(k);
            }
            e.key(KeyCode::Enter);
            assert_eq!(e.state.property(false), 0xabc123);
            let mut image = e.output().unwrap();
            let sample = ((395 - e.state.sel.t) * image.w + 700 - e.state.sel.l) as usize;
            assert_eq!(image.pixels()[sample] & 0xffffff, 0xabc123);
            e.state.history.undo();
            assert_eq!(e.state.property(false), COLORS[0]);
            e.state.history.undo();
            assert_eq!(e.state.property(true), 12);
            let corner = e
                .state
                .shape_handles(e.state.history.marks[4].bounds())
                .handles()[4];
            drag_to(&mut e, corner, pt(corner.x + 20, corner.y + 18));
            assert_eq!(e.state.history.marks[4].end, pt(840, 573));
        }
    }
}

fn bgr(c: u32) -> u32 {
    (c.swap_bytes() >> 8) & 0xffffff
}

pub(super) unsafe fn shape(dc: HDC, a: Area, r: i32, stroke: u32, width: i32, fill: Option<u32>) {
    let pen = CreatePen(PS_SOLID, width, bgr(stroke));
    let brush = fill.map(|c| CreateSolidBrush(bgr(c)));
    let op = SelectObject(dc, pen);
    let ob = SelectObject(dc, brush.unwrap_or_else(|| GetStockObject(NULL_BRUSH)));
    RoundRect(dc, a.l, a.t, a.r, a.b, r * 2, r * 2);
    SelectObject(dc, op);
    SelectObject(dc, ob);
    DeleteObject(pen);
    if let Some(b) = brush {
        DeleteObject(b);
    }
}

fn enter_text(e: &mut Editor, value: &str) {
    for unit in value.encode_utf16() {
        e.state.character(unit);
    }
}

#[test]
fn reedit_text_preserves_order_and_undo() {
    let mut e = sample();
    let p = pt(640, 480);
    e.key(KeyCode::KeyT);
    drag_to(&mut e, p, p);
    enter_text(&mut e, "原文字👩‍💻");
    e.key(KeyCode::Enter);
    e.key(KeyCode::KeyR);
    drag_to(&mut e, pt(850, 510), pt(922, 620));
    e.key(KeyCode::KeyV);
    let inside = pt(661, 491);
    drag_to(&mut e, inside, inside);
    assert_eq!(e.state.selected, Some(4));
    assert_eq!(e.key(KeyCode::Enter), None);
    assert!(e.state.typing());
    e.key(KeyCode::Backspace);
    assert_eq!(e.state.history.marks[4].text, "原文字");
    e.key(KeyCode::Home);
    e.key(KeyCode::Delete);
    e.key(KeyCode::ArrowRight);
    enter_text(&mut e, "本");
    e.key(KeyCode::End);
    enter_text(&mut e, "🚀");
    let size = e.size_box().unwrap();
    let step = pt(size.r - 9, size.t + 6);
    drag_to(&mut e, step, step);
    e.state.apply_property(false, 0x123456);
    assert!(e.render(true));
    assert_eq!(e.key(KeyCode::Enter), None);
    assert_eq!(e.state.history.marks.len(), 6);
    let m = &e.state.history.marks[4];
    assert_eq!(
        (&*m.text, m.color, m.width, m.start),
        ("文本字🚀", 0x123456, 21, p)
    );
    e.state.history.undo();
    let m = &e.state.history.marks[4];
    assert_eq!(
        (&*m.text, m.color, m.width, m.start),
        ("原文字👩‍💻", COLORS[0], 20, p)
    );
    assert_eq!(e.state.history.marks[5].tool, Tool::Rect);
    e.state.history.redo();
    assert_eq!(e.state.history.marks[4].text, "文本字🚀");
    drag_to(&mut e, inside, inside);
    e.mouse_down(true);
    e.release();
    assert!(e.state.typing());
    enter_text(&mut e, "取消");
    e.state.apply_property(true, 15);
    assert_eq!(e.key(KeyCode::Escape), None);
    assert_eq!(e.state.history.marks[4].text, "文本字🚀");
    assert_eq!(e.state.history.marks[4].width, 21);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[4].text, "原文字👩‍💻");
}

#[test]
fn select_replace_clear_and_export_text() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        let p = pt(625, 460);
        e.key(KeyCode::KeyT);
        drag_to(&mut e, p, p);
        enter_text(&mut e, "修改这里");
        e.key(KeyCode::Enter);
        let mut before = e.output().unwrap();
        let a = e.mark_bounds(&e.state.history.marks[4]);
        let near = pt(a.l + 2, a.t + a.h() / 2);
        drag_to(&mut e, near, near);
        assert!(e.state.typing());
        let mut unchanged = e.output().unwrap();
        assert!(before.pixels() == unchanged.pixels());
        e.key(KeyCode::KeyV);
        drag_to(&mut e, near, near);
        drag_to(&mut e, near, near);
        assert!(e.state.typing());
        let end = pt(a.r, near.y);
        drag_to(&mut e, near, end);
        assert!(e.render(true));
        enter_text(&mut e, "替换");
        let blank = pt(760, 568);
        drag_to(&mut e, blank, blank);
        assert!(!e.state.typing());
        assert_eq!(e.state.history.marks[4].text, "替换");
        drag_to(&mut e, near, near);
        e.key(KeyCode::Enter);
        e.key(KeyCode::Backspace);
        e.key(KeyCode::Backspace);
        e.key(KeyCode::Enter);
        assert_eq!(e.state.history.marks.len(), 4);
        e.state.history.undo();
        assert_eq!(e.state.history.marks[4].text, "替换");
        e.state.history.undo();
        assert_eq!(e.state.history.marks[4].text, "修改这里");
    }
}

#[test]
fn text_window_input() {
    let mut e = sample();
    let mut mark = Mark::new(Tool::Text, pt(620, 470), COLORS[1], 20);
    mark.text = "原文字".into();
    e.state.history.commit(mark);
    e.state.tool = None;
    let mut session = Session::new(&mut e);
    for button in [Button::Down, Button::Up, Button::Double, Button::Up] {
        assert!(session.input(Input::Pointer(button, pt(645, 480), None, 0)));
    }
    assert!(session.ime().is_some());
    for key in [KeyCode::End, KeyCode::Backspace] {
        assert!(session.input(Input::Key(key, false)));
    }
    session.redraw();
    let before = session.frame().to_vec();
    assert!(session.input(Input::Preedit("gao".into(), Some(3))));
    session.redraw();
    assert!(session.frame() != before);
    assert!(session.input(Input::Preedit(String::new(), None)));
    session.redraw();
    assert!(session.frame() == before);
    assert!(session.input(Input::Text("稿".into())));
    assert!(session.input(Input::Key(KeyCode::Enter, false)));
    assert!(session.ime().is_none());
    assert!(!session.input(Input::Key(KeyCode::F3, false)));
    assert!(session.pinned.is_some());
    assert_eq!(e.state.history.marks[4].text, "原文稿");
    e.state.history.undo();
    assert_eq!(e.state.history.marks[4].text, "原文字");
}

#[test]
fn plain_step_never_draws_a_leader() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        e.key(KeyCode::KeyN);
        assert!(!e.state.step_arrow);
        let p = pt(620, 465);
        let q = pt(863, 367);
        for end in [p, pt(621, 466), q] {
            e.motion(p);
            assert_eq!(e.press(), None);
            e.motion(end);
            let draft = e.state.pending.as_ref().unwrap();
            assert_eq!(draft.start, draft.end);
            assert!(!draft.has_leader());
            let center = draft.start;
            assert_eq!(center, end);
            assert!(e.render(true));
            e.release();
            let m = &e.state.history.marks[4];
            assert_eq!((m.start, m.end), (center, center));
            assert!(!m.has_leader());
            let mut actual = e.output().unwrap();
            e.state.history.undo();
            drag_to(&mut e, center, center);
            let mut expected = e.output().unwrap();
            assert!(actual.pixels() == expected.pixels());
            e.state.history.undo();
        }
    }
}

#[test]
fn plain_step_controls_only_add_leader_by_explicit_choice() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        e.key(KeyCode::KeyN);
        let center = pt(680, 460);
        drag_to(&mut e, center, center);
        e.key(KeyCode::KeyV);
        drag_to(&mut e, center, center);
        assert_eq!(e.state.selected, Some(4));
        assert!(e.state.plain_step());
        let a = e.state.history.marks[4].badge_bounds();
        let handle = e.state.shape_handles(e.state.step_outline(a)).handles()[4];
        let delta = e.state.px(14);
        drag_to(&mut e, handle, pt(handle.x + delta, handle.y + delta));
        assert!(e.state.history.marks[4].radius() > a.w() / 2);
        assert!(e.state.plain_step());
        let from = e.state.history.marks[4].start;
        let to = pt(from.x - 80, from.y - 20);
        drag_to(&mut e, from, to);
        assert_eq!(e.state.history.marks[4].start, to);
        assert!(e.state.plain_step());
        let popup = draw::quick(e.state.history.marks[4].badge_bounds(), &e);
        let step = pt(popup.l + e.state.px(149), popup.t + e.state.px(12));
        drag_to(&mut e, step, step);
        assert_eq!(e.state.history.marks[4].width, 3);
        assert!(e.state.plain_step());
        let opts = bars(&e).1;
        let swatch = pt(opts.r - e.state.px(96), opts.t + e.state.px(16));
        drag_to(&mut e, swatch, swatch);
        assert_eq!(e.state.history.marks[4].color, COLORS[2]);
        assert!(e.state.plain_step());
        let add = pt(popup.l + e.state.px(65), popup.t + e.state.px(18));
        drag_to(&mut e, add, add);
        assert!(e.state.history.marks[4].has_leader());
        let opts = bars(&e).1;
        let plain = pt(opts.l + e.state.px(29), opts.t + e.state.px(16));
        drag_to(&mut e, plain, plain);
        assert!(e.state.plain_step());
        e.state.history.undo();
        assert!(!e.state.plain_step());
        e.state.history.redo();
        assert!(e.state.plain_step());
        let next = pt(820, 540);
        e.key(KeyCode::KeyN);
        drag_to(&mut e, center, next);
        assert_eq!(e.state.history.marks[5].start, next);
        assert!(!e.state.history.marks[5].has_leader());
    }
}

#[test]
fn capture_pointer_states() {
    use cursor::Kind::*;
    let mut e = sample();
    e.state.selected = None;
    e.state.tool = None;
    for (p, expected) in e
        .state
        .sel
        .handles()
        .into_iter()
        .zip([NwSe, Ns, NeSw, Ew, NwSe, Ns, NeSw, Ew])
    {
        e.motion(p);
        assert_eq!(e.cursor_kind(), expected);
    }
    e.motion(pt(610, 440));
    assert_eq!(e.cursor_kind(), Move);
    for (tool, expected) in TOOLS.into_iter().zip([
        Shape,
        Shape,
        Arrow,
        Pen,
        Highlighter,
        Eraser,
        Mosaic,
        Text,
        Stamp,
    ]) {
        e.state.tool = Some(tool);
        assert_eq!(e.cursor_kind(), expected);
    }
    e.state.tool = Some(Tool::Pen);
    e.press();
    e.motion(pt(30, 40));
    assert_eq!(e.cursor_kind(), Pen);
    e.release();
    assert_eq!(e.cursor_kind(), Aim);
    e.state.chosen = false;
    e.motion(pt(350, 260));
    assert_eq!(e.cursor_kind(), Pointer);
    e.press();
    assert_eq!(e.cursor_kind(), Aim);
}

#[test]
fn brush_properties_and_undo() {
    let mut e = sample();
    e.key(KeyCode::KeyH);
    assert_eq!(e.state.tool, Some(Tool::Highlighter));
    let a = bars(&e).1;
    assert_eq!(a.w(), 424);
    let click = |e: &mut Editor, x| {
        let p = pt(a.l + x, a.t + 16);
        drag_to(e, p, p);
    };
    click(&mut e, 38);
    click(&mut e, 270);
    click(&mut e, 418);
    assert_eq!(e.state.highlight.color, 0xff9ec7);
    assert_eq!((e.state.highlight.flex, e.state.highlight.width), (16, 6));
    drag_to(&mut e, pt(610, 520), pt(760, 520));
    e.key(KeyCode::KeyV);
    let p = pt(690, 525);
    drag_to(&mut e, p, p);
    assert_eq!(e.state.selected, Some(4));
    click(&mut e, 346);
    assert_eq!(e.state.history.marks[4].flex, 4);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[4].flex, 16);
    click(&mut e, 16);
    assert_eq!(e.state.history.marks[4].color, 0xfacc15);
    click(&mut e, 105);
    assert!(e.state.edit.is_some());
    e.state.end_edit(false);
    for key in [KeyCode::KeyP, KeyCode::KeyB] {
        e.key(key);
        assert_eq!(e.state.tool, Some(Tool::Pen));
        assert_eq!(e.state.active_color(), 0x1e1b2e);
    }
}

#[test]
#[ignore = "opens the synthetic capture window for brush verification"]
fn stitch_brushes() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        for (tool, name) in [
            (Tool::Highlighter, "marker"),
            (Tool::Pen, "pen"),
            (Tool::Eraser, "eraser"),
        ] {
            if tool == Tool::Eraser {
                e.key(KeyCode::KeyE);
                drag_to(&mut e, pt(440, 504), pt(440, 578));
                drag_to(&mut e, pt(800, 600), pt(800, 715));
                e.motion(pt(949, 646));
            } else {
                e.state.tool = Some(tool);
                for j in 0..=75 {
                    let t = j as f32 / 75.;
                    e.input = possu_capture::brush::Input {
                        time_ms: j * 9,
                        pressure: Some((t * std::f32::consts::PI).sin().max(0.08)),
                        shift: false,
                    };
                    let p = if tool == Tool::Highlighter {
                        pt(327 + j as i32 * 3, 532)
                    } else {
                        pt(650 + j as i32 * 5, 670 + (26. * (t * 13.).sin()) as i32)
                    };
                    e.motion(p);
                    if j == 0 {
                        e.press();
                    }
                }
                e.release();
                // Same logical points and pressures as scripts/visual/brush-reference.cjs.
                let mark = e.state.history.marks.last().unwrap();
                let bounds = mark.bounds();
                let local = mark.transformed(area(
                    bounds.l - mark.start.x + 20,
                    bounds.t - mark.start.y + 48,
                    bounds.w(),
                    bounds.h(),
                ));
                let width = if tool == Tool::Highlighter { 265 } else { 415 };
                let mut canvas = Surface::new(width, 96).unwrap();
                canvas.pixels().fill(0xffffff);
                draw::annotations(
                    &mut canvas,
                    area(0, 0, width, 96),
                    &History::default(),
                    Some(&local),
                    None,
                    None,
                );
                canvas
                    .encode(
                        std::fs::File::create(format!(
                            "../../target/capture-{name}-stroke-client.png"
                        ))
                        .unwrap(),
                    )
                    .unwrap();
                e.motion(pt(720, 655));
            }
            assert!(e.render(true));
            hwnd_owner.present(e.frame.rgb(), (1280, 1024));
            let mut shot = backend::snapshot(hwnd, 1280, 1024);
            assert_eq!(shot.pixels(), e.frame.pixels());
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        drop(hwnd_owner);
    }
}

#[test]
fn eraser_controls_and_output() {
    let mut e = sample();
    let original = e.output().unwrap().pixels().to_vec();
    e.key(KeyCode::KeyE);
    assert_eq!(e.state.tool, Some(Tool::Eraser));
    let opts = bars(&e).1;
    assert_eq!(opts.w(), 438);
    let pos = |x| pt(opts.l + x, opts.t + 16);
    for (x, size) in [(30, 12), (120, 40), (75, 24)] {
        drag_to(&mut e, pos(x), pos(x));
        assert_eq!(e.state.eraser_size, size);
    }
    drag_to(&mut e, pos(197), pos(269));
    assert_eq!(e.state.eraser_size, 64);
    drag_to(&mut e, pt(314, 322), pt(950, 578));
    assert!(e.output().unwrap().pixels() == original);
    e.state.tool = Some(Tool::Highlighter);
    drag_to(&mut e, pt(410, 532), pt(570, 532));
    e.key(KeyCode::KeyE);
    e.motion(pt(470, 532));
    assert_eq!(e.cursor_kind(), cursor::Kind::Eraser);
    e.press();
    e.release();
    let mut out = e.output().unwrap();
    let i = (532 - 226) * 840 + 470 - 280;
    assert_eq!(out.pixels()[i], original[i]);
    assert_ne!(out.pixels()[i + 60], original[i + 60]);
}

#[test]
fn sampler_preserves_selection_and_history() {
    let mut e = sample();
    e.state.tool = None;
    e.state.selected = Some(0);
    let old = e.state.history.marks[0].color;
    let bar = bars(&e).0;
    e.motion(pt(bar.l + 401, bar.t + 20));
    e.press();
    e.release();
    assert!(e.sampler == Some(Sampler::Editor));
    assert_eq!(e.state.selected, Some(0));
    e.motion(pt(18, 20));
    let color = e.source.sample(pt(18, 20)).unwrap();
    assert_ne!(old, color);
    assert_eq!(e.cursor_kind(), cursor::Kind::Picker);
    assert_eq!(e.sample_key(KeyCode::Enter, true), Some(Action::CopySample));
    assert_eq!(e.state.history.marks[0].color, old);
    e.key(KeyCode::Escape);
    assert!(e.sampler.is_none());
    e.key(KeyCode::KeyI);
    e.confirm_sample(false);
    assert_eq!(e.state.history.marks[0].color, color);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[0].color, old);
    e.state.selected = None;
    e.state.tool = Some(Tool::Highlighter);
    e.key(KeyCode::KeyI);
    e.motion(pt(325, 352));
    let original = e.source.sample(e.state.cursor).unwrap();
    e.sample_key(KeyCode::Space, false);
    assert_eq!(e.state.highlight.color, original);
    assert_eq!(e.state.tool, Some(Tool::Highlighter));
}

#[test]
fn standalone_sampler_edges_and_confirmation() {
    let mut e = sample();
    e.state.chosen = false;
    e.sampler = Some(Sampler::Standalone);
    e.motion(pt(1279, 1023));
    e.sample_key(KeyCode::ArrowRight, false);
    e.sample_key(KeyCode::ArrowDown, true);
    assert_eq!(e.state.cursor, pt(1279, 1023));
    e.sample_key(KeyCode::ArrowLeft, true);
    e.sample_key(KeyCode::ArrowUp, false);
    assert_eq!(e.state.cursor, pt(1269, 1022));
    for p in [pt(0, 0), pt(1279, 1023), pt(2, 1023), pt(1279, 0)] {
        e.motion(p);
        assert!(e.render(true));
        assert_eq!(e.frame.sample(p), e.source.sample(p));
    }
    assert_eq!(e.press(), Some(Action::Color));
    assert_eq!(e.key(KeyCode::Enter), Some(Action::Color));
    assert_eq!(e.key(KeyCode::Escape), Some(Action::Cancel));
}

#[test]
#[ignore]
fn stitch_samplers() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        for (mode, name) in [
            (Sampler::Editor, "eyedropper"),
            (Sampler::Standalone, "sampler"),
        ] {
            e.sampler = Some(mode);
            e.motion(pt(958, 265));
            assert!(e.render(true));
            hwnd_owner.present(e.frame.rgb(), (1280, 1024));
            let mut shot = backend::snapshot(hwnd, 1280, 1024);
            assert_eq!(shot.pixels(), e.frame.pixels());
            assert_eq!(shot.sample(pt(1038, 345)), e.source.sample(e.state.cursor));
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        drop(hwnd_owner);
    }
}

#[test]
fn ruler_overlay_has_no_export_or_history_effect() {
    let mut e = sample();
    let image = e.output().unwrap().pixels().to_vec();
    let bar = bars(&e).0;
    let button = pt(bar.l + 437, bar.t + 20);
    drag_to(&mut e, button, button);
    assert!(e.ruler.is_some());
    drag_to(&mut e, pt(360, 401), pt(600, 445));
    assert_eq!(e.cursor_kind(), cursor::Kind::Ruler);
    let line = e.ruler.as_ref().unwrap().measurement.unwrap();
    assert_eq!(line.readout(), "240 × 44 px (L: 244.0 px)");
    let a = e.readout_box(line);
    e.motion(pt(a.l + 8, a.t + 8));
    assert_eq!(e.press(), Some(Action::CopyDistance));
    e.release();
    assert_eq!(
        e.ruler_key(KeyCode::KeyC, true, false),
        Some(Action::CopyDistance)
    );
    e.ruler_key(KeyCode::ArrowRight, false, true);
    e.ruler_key(KeyCode::ArrowUp, false, false);
    assert_eq!(
        e.ruler.as_ref().unwrap().measurement.unwrap().end,
        pt(610, 444)
    );
    assert!(e.render(true));
    assert!(e.output().unwrap().pixels() == image);
    assert_eq!(e.key(KeyCode::KeyR), None);
    assert!(e.ruler.as_ref().unwrap().measurement.is_none());
    assert_eq!(e.key(KeyCode::Escape), None);
    assert!(e.ruler.is_none());
    assert_eq!(e.state.history.marks.len(), 4);
    assert_eq!(e.state.tool, Some(Tool::Rect));
}

#[test]
fn standalone_ruler_edges_and_snap() {
    let mut e = sample();
    e.state.chosen = false;
    e.ruler = Some(Ruler::default());
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        e.input.shift = true;
        drag_to(&mut e, pt(300, 100), pt(0, 20));
        let m = e.ruler.as_ref().unwrap().measurement.unwrap();
        assert_eq!(m.end, pt(0, 100));
        assert_eq!(m.dimensions(), (300, 0, 300.));
        e.input.shift = false;
        drag_to(&mut e, pt(240, 120), pt(1279, 1023));
        let m = e.ruler.as_ref().unwrap().measurement.unwrap();
        let a = e.readout_box(m);
        assert!(a.l >= 0 && a.t >= 0 && a.r <= 1280 && a.b <= 1024 && !a.contains(m.end));
        assert!(e.render(true));
    }
    assert_eq!(e.key(KeyCode::Escape), Some(Action::Cancel));
}

#[test]
#[ignore]
fn stitch_ruler() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        for name in ["measure", "ruler"] {
            if name == "measure" {
                e.key(KeyCode::KeyD);
            } else {
                e.state.chosen = false;
                e.ruler = Some(Ruler::default());
            }
            drag_to(&mut e, pt(310, 335), pt(558, 481));
            assert!(e.render(true));
            hwnd_owner.present(e.frame.rgb(), (1280, 1024));
            let mut shot = backend::snapshot(hwnd, 1280, 1024);
            assert_eq!(shot.pixels(), e.frame.pixels());
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        drop(hwnd_owner);
    }
}

#[test]
fn frozen_pointer_export() {
    unsafe {
        let mut e = sample();
        let mut plain = e.output().unwrap();
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        let point = pt(940, 560);
        e.pointer = cursor::copy(cursor, point);
        assert_eq!(plain.pixels(), e.output().unwrap().pixels());
        e.show_pointer = true;
        e.state.cursor = pt(411, 400);
        let mut visible = e.output().unwrap();
        let changes = visible
            .pixels()
            .iter()
            .zip(plain.pixels())
            .enumerate()
            .filter(|(_, (a, b))| **a & 0xffffff != **b & 0xffffff)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        assert!(!changes.is_empty());
        assert!(e.render(true));
        for i in changes {
            let x = i % 840 + 280;
            let y = i / 840 + 226;
            assert_eq!(visible.pixels()[i], e.frame.pixels()[y * 1280 + x]);
        }
        e.pointer = cursor::copy(cursor, pt(e.state.sel.l - 1, 560));
        assert_eq!(plain.pixels(), e.output().unwrap().pixels());
        e.pointer = cursor::copy(cursor, point);
        e.show_pointer = false;
        assert_eq!(plain.pixels(), e.output().unwrap().pixels());
    }
}

#[test]
#[ignore = "shows the synthetic selection with a frozen Windows pointer"]
fn frozen_pointer_window() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        e.pointer = cursor::copy(LoadCursorW(null_mut(), IDC_ARROW), pt(940, 560));
        let hwnd_owner = window(&mut e).unwrap();
        let hwnd = hwnd_owner.raw();
        e.motion(pt(411, 400));
        for (show, name) in [(false, "off"), (true, "on"), (false, "restored")] {
            e.show_pointer = show;
            assert!(e.render(true));
            hwnd_owner.present(e.frame.rgb(), (1280, 1024));
            let mut shot = Surface::new(1280, 1024).unwrap();
            let dc = GetDC(hwnd);
            assert_ne!(BitBlt(shot.dc(), 0, 0, 1280, 1024, dc, 0, 0, SRCCOPY), 0);
            ReleaseDC(hwnd, dc);
            shot.encode(std::fs::File::create(format!("../../target/ptr-{name}.png")).unwrap())
                .unwrap();
        }
        assert!(Session::new(&mut e).input(Input::Shortcut));
        assert!(e.show_pointer);
        drop(hwnd_owner);
    }
}

pub(super) unsafe fn create_font(size: i32, weight: i32, face: *const u16) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        ANTIALIASED_QUALITY as _,
        0,
        face,
    )
}
#[cfg(test)]
pub(super) unsafe fn label_with_font(dc: HDC, a: Area, s: &str, f: HFONT, color: u32) {
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, (color.swap_bytes() >> 8) & 0xffffff);
    let mut r = RECT {
        left: a.l,
        top: a.t,
        right: a.r,
        bottom: a.b,
    };
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(dc, old);
}

#[test]
#[ignore = "isolated desktop only, reopens the window and verifies live ink"]
fn live_editor() {
    use std::{thread, time::Duration};
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        e.state.tool = None;
        for n in 0..5 {
            if n == 1 {
                // Return from a modal preview to the same editor event loop.
                let (preview, _, _) = backend::preview().unwrap();
                preview.show();
                PostMessageW(preview.raw(), WM_CLOSE, 0, 0);
                let _guard = preview.timer(1, 3000);
                loop {
                    match preview.event().unwrap() {
                        Event::Close => break,
                        Event::Timer(_) => panic!("preview did not close"),
                        _ => {}
                    }
                }
            }
            if n >= 2 {
                e = sample();
                e.state.tool = Some(if n == 2 { Tool::Pen } else { Tool::Number });
                e.state.step_mode(n == 4);
            }
            let worker = thread::spawn(move || {
                for _ in 0..120 {
                    thread::sleep(Duration::from_millis(50));
                    let hwnd = FindWindowW(null(), CAPTURE_TITLE);
                    let mut pid = 0;
                    if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
                        continue;
                    }
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    if pid != std::process::id() {
                        continue;
                    }
                    thread::sleep(Duration::from_millis(350));
                    if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                        || pid != std::process::id()
                        || IsWindowVisible(hwnd) == 0
                    {
                        continue;
                    }
                    if n >= 2 {
                        // Target only this synthetic editor. Keep the cursor on
                        // the user's desktop untouched and sample before release.
                        let send = |event, x: i32, y: i32| {
                            PostMessageW(hwnd, event, 0, ((y << 16) | x) as isize)
                        };
                        send(WM_MOUSEMOVE, 460, 510);
                        send(WM_LBUTTONDOWN, 460, 510);
                        for i in 1..=100 {
                            send(
                                WM_MOUSEMOVE,
                                460 + i * 5,
                                510 + ((i as f32 * 0.12).sin() * 45.) as i32,
                            );
                            if i % 5 == 0 {
                                thread::sleep(Duration::from_millis(10));
                            }
                        }
                        thread::sleep(Duration::from_millis(200));
                        if GetWindowThreadProcessId(hwnd, &mut pid) == 0
                            || pid != std::process::id()
                            || IsWindowVisible(hwnd) == 0
                        {
                            continue;
                        }
                    }
                    let shot = Surface::new(1280, 1024).unwrap();
                    let dc = GetDC(hwnd);
                    if dc.is_null() {
                        continue;
                    }
                    let ok = BitBlt(shot.dc(), 0, 0, 1280, 1024, dc, 0, 0, SRCCOPY);
                    ReleaseDC(hwnd, dc);
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    assert_ne!(ok, 0);
                    return shot.rgb().to_vec();
                }
                panic!("missing editor")
            });
            assert!(edit(&mut e).is_none());
            let pixels = worker.join().unwrap();
            if n >= 2 {
                let mark = e.state.pending.as_ref().unwrap();
                if n == 2 {
                    assert!(mark.tool == Tool::Pen && mark.path.len() > 8);
                } else {
                    assert_eq!(mark.tool, Tool::Number);
                    assert_eq!(mark.has_leader(), n == 4);
                    assert!(mark.end.x > 920);
                }

                let live = e.frame.rgb().to_vec();
                e.render(true);
                assert!(live == e.frame.rgb());
                for y in 430..585 {
                    for x in 430..990 {
                        let i = y * 1280 + x;
                        assert_eq!(pixels[i] & 0xffffff, live[i] & 0xffffff);
                    }
                }
            }
            let matches = pixels
                .iter()
                .zip(e.frame.rgb())
                .filter(|(a, b)| (*a ^ *b) & 0xffffff == 0)
                .count();
            assert!(
                matches > 1280 * 1024 * 95 / 100,
                "only {matches} pixels matched"
            );
            let mut shot = Surface::software(1280, 1024).unwrap();
            shot.pixels().copy_from_slice(&pixels);
            shot.encode(std::fs::File::create(format!("../../target/overlay-{n}.png")).unwrap())
                .unwrap();
        }
    }
}

#[test]
fn overlay_pressure_and_release() {
    let mut e = sample();
    e.state.tool = Some(Tool::Pen);
    let mut session = Session::new(&mut e);
    for (button, x, force) in [
        (Button::Down, 440, 0.2),
        (Button::Move, 530, 0.85),
        (Button::Up, 560, 0.5),
    ] {
        assert!(session.input(Input::Pointer(button, pt(x, 520), Some(force), x as u32)));
    }
    assert_eq!(e.input.pressure, Some(0.5));
    assert_eq!(e.state.history.marks.last().unwrap().tool, Tool::Pen);
    assert!(e.state.drag.is_none());
}

#[test]
#[ignore = "opens a real transparent pin on a white synthetic desktop"]
fn stitch_pin() {
    use possu_capture::{
        overlay::{EventLoopBuilderExtWindows, ModifiersState},
        pin::{self, Action as Cmd, Controls},
    };
    use std::time::{Duration, Instant};
    struct Fixture {
        backing: HWND,
        start: Instant,
        stage: usize,
        shot: cpui_render::Capture,
        toolbar: Option<(cpui_render::Capture, Area, f32)>,
        scale: f32,
    }
    impl Controls for Fixture {
        fn frame(&mut self, f: &mut cpui_render::Frame<'_>) {
            self.scale = f.scale();
            f.capture_into(f.bounds(), &mut self.shot);
        }
        fn toolbar_frame(&mut self, f: &mut cpui_render::Frame<'_>, bounds: Area) {
            self.toolbar = Some((f.capture(f.bounds()), bounds, f.scale()));
        }
        fn focus(&mut self, _: bool) {}
        fn matches(&self, _: KeyCode, _: ModifiersState) -> bool {
            false
        }
        fn menu(&self) -> Option<Cmd> {
            None
        }
        fn through(&mut self, _: bool) -> bool {
            true
        }
        fn warning(&self, reason: &str) {
            panic!("{reason}")
        }
        fn poll(&mut self) -> Option<Cmd> {
            let delay = [80, 3100, 200, 200][self.stage];
            if self.start.elapsed() < Duration::from_millis(delay) {
                return None;
            }
            let name = ["client", "idle", "through", "restored"][self.stage];
            unsafe {
                let hwnd = FindWindowW(null(), windows_sys::w!("Possu Pin"));
                let mut pid = 0;
                assert!(
                    !hwnd.is_null()
                        && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                        && pid == std::process::id()
                        && IsWindowVisible(hwnd) != 0
                );
                assert!(backend::sync_desktop());
                let mut rect = RECT::default();
                assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
                let hit = WindowFromPoint(POINT { x: 720, y: 600 });
                let mut shot = Surface::new(2560, 2048).unwrap();
                shot.pixels().fill(0xffffff);
                assert_eq!(hit, if self.stage == 2 { self.backing } else { hwnd });
                if self.stage == 2 {
                    assert_ne!(GetForegroundWindow(), hwnd);
                }
                assert_eq!((rect.left, rect.top), (464, 356));
                // The layered window has no GDI backing DC. Read back its actual
                // CPUI frame, preserving premultiplied alpha over the white fixture.
                use cpui_render::{Color, Renderer};
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                let mut renderer = Renderer::offscreen(
                    w as f32 / self.scale,
                    h as f32 / self.scale,
                    self.scale,
                    Color::hex(0),
                )
                .unwrap();
                renderer.set_transparent(true);
                assert!(renderer.draw(|frame| frame.restore(&self.shot, Color::hex(0).alpha(0.))));
                let frame = renderer.snapshot().unwrap();
                assert_eq!((frame.width, frame.height), (w as u32, h as u32));
                let pixels = shot.pixels();
                assert_eq!(
                    frame.pixels[((600 - rect.top) * w + 720 - rect.left) as usize] >> 24,
                    if self.stage == 2 { 199 } else { 255 }
                );
                for (y, row) in frame.pixels.chunks_exact(w as usize).enumerate() {
                    let start = (rect.top as usize + y) * 2560 + rect.left as usize;
                    for (pixel, &src) in pixels[start..start + w as usize].iter_mut().zip(row) {
                        *pixel = (src & 0xffffff) + (255 - (src >> 24)) * 0x010101;
                    }
                }
                if self.stage == 2 {
                    let (capture, b, scale) = self.toolbar.take().unwrap();
                    let controls = FindWindowW(null(), windows_sys::w!("Possu Pin Controls"));
                    assert!(!controls.is_null());
                    assert_eq!(
                        WindowFromPoint(POINT {
                            x: b.r - 30,
                            y: b.t + 24
                        }),
                        controls
                    );
                    let mut renderer = Renderer::offscreen(
                        b.w() as f32 / scale,
                        b.h() as f32 / scale,
                        scale,
                        Color::hex(0),
                    )
                    .unwrap();
                    renderer.set_transparent(true);
                    assert!(renderer.draw(|f| f.restore(&capture, Color::hex(0).alpha(0.))));
                    for (y, row) in renderer
                        .snapshot()
                        .unwrap()
                        .pixels
                        .chunks_exact(b.w() as usize)
                        .enumerate()
                    {
                        let start = (b.t as usize + y) * 2560 + b.l as usize;
                        for (p, &src) in pixels[start..start + b.w() as usize].iter_mut().zip(row) {
                            *p = (src & 0xffffff) + (255 - (src >> 24)) * 0x010101;
                        }
                    }
                }
                if self.stage == 0 {
                    assert_eq!(pixels[700 * 2560 + 560], possu_core::brand::BRAND);
                }
                // Native-resolution detail for reviewing the small marker on a 2x display.
                let mut corner = Surface::software(220, 140).unwrap();
                assert!(corner.copy(&mut shot, area(480, 410, 220, 140), 0, 0));
                corner
                    .encode(
                        std::fs::File::create(format!(
                            "../../target/capture-pin-{name}-corner.png"
                        ))
                        .unwrap(),
                    )
                    .unwrap();
                shot.encode(
                    std::fs::File::create(format!("../../target/capture-pin-{name}.png")).unwrap(),
                )
                .unwrap();
            }
            self.stage += 1;
            self.start = Instant::now();
            match self.stage {
                1 => None,
                2 => Some(Cmd::Enable),
                3 => Some(Cmd::Restore),
                _ => Some(Cmd::Close),
            }
        }
    }
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let backing = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP | WS_VISIBLE | 6 | 256,
            0,
            0,
            2560,
            2048,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!backing.is_null());
        let mut f = Fixture {
            backing,
            start: Instant::now(),
            stage: 0,
            shot: Default::default(),
            toolbar: None,
            scale: 1.,
        };
        pin::run(
            &vec![0xffffff; 1680 * 1040],
            area(560, 452, 1680, 1040),
            &[Display {
                rect: area(0, 0, 2560, 2048),
                dpi: 192,
            }],
            &mut f,
            |b| {
                b.with_any_thread(true);
            },
        )
        .unwrap();
        assert_eq!(f.stage, 4);
        DestroyWindow(backing);
    }
}

#[test]
#[ignore = "clicks the pin button in a real editor on an isolated desktop"]
fn live_toolbar_pin() {
    use std::{thread, time::Duration};
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
        let seq = GetClipboardSequenceNumber();
        let mut e = sample();
        let bar = bars(&e).0;
        let click = pt(bar.l + 674, bar.t + 20);
        let sel = e.state.sel;
        let worker = thread::spawn(move || {
            let find = |title| {
                let hwnd = FindWindowW(null(), title);
                let mut pid = 0;
                if !hwnd.is_null()
                    && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == std::process::id()
                    && IsWindowVisible(hwnd) != 0
                {
                    Some(hwnd)
                } else {
                    None
                }
            };
            let mut sent = false;
            for _ in 0..150 {
                thread::sleep(Duration::from_millis(50));
                if !sent && let Some(hwnd) = find(CAPTURE_TITLE) {
                    thread::sleep(Duration::from_millis(250));
                    for m in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                        assert_ne!(
                            PostMessageW(hwnd, m, 0, ((click.y << 16) | click.x) as isize),
                            0
                        );
                    }
                    sent = true;
                }
                if let Some(hwnd) = find(windows_sys::w!("Possu Pin")) {
                    let mut results = vec![];
                    for ms in [180, 3000] {
                        thread::sleep(Duration::from_millis(ms));
                        let mut r = RECT::default();
                        GetWindowRect(hwnd, &mut r);
                        let hit = WindowFromPoint(POINT {
                            x: sel.l + 100,
                            y: sel.t + 100,
                        });
                        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                        results.push((IsWindowVisible(hwnd), hit == hwnd, r.left, r.top, style));
                    }
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    assert!(
                        results.iter().all(|&(v, hit, x, y, style)| v != 0
                            && hit
                            && x <= sel.l
                            && y <= sel.t
                            && style & WS_EX_TOPMOST as isize != 0
                            && style & WS_EX_LAYERED as isize != 0),
                        "{results:?}"
                    );
                    return;
                }
            }
            if let Some(hwnd) = find(CAPTURE_TITLE) {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            panic!("editor click sent={sent}, no pin");
        });
        let image = edit(&mut e).expect("toolbar pin");
        assert_eq!((image.w, image.h), (sel.w(), sel.h()));
        drop(e);
        pin(image, pt(sel.l, sel.t));
        worker.join().unwrap();
        assert_eq!(seq, GetClipboardSequenceNumber());
    }
}

#[test]
#[ignore = "clicks through, restores, and closes from a real independent toolbar"]
fn live_pin_close() {
    use std::{thread, time::Duration};
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let worker = thread::spawn(|| {
            let find = |title| {
                let h = FindWindowW(null(), title);
                let mut pid = 0;
                (!h.is_null()
                    && GetWindowThreadProcessId(h, &mut pid) != 0
                    && pid == std::process::id()
                    && IsWindowVisible(h) != 0)
                    .then_some(h)
            };
            let wait = |title| {
                for _ in 0..100 {
                    thread::sleep(Duration::from_millis(40));
                    if let Some(h) = find(title) {
                        return h;
                    }
                }
                panic!("missing test window");
            };
            let pin = wait(windows_sys::w!("Possu Pin"));
            let click = |h, x, y| {
                for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    assert_ne!(PostMessageW(h, msg, 0, ((y << 16) | x) as isize), 0);
                }
            };
            let mut r = RECT::default();
            GetWindowRect(pin, &mut r);
            let tag = windows_sys::w!("Possu Pin Controls");
            for close in [false, true] {
                click(pin, 640 - 75 - r.left + i32::from(close), 300 - 17 - r.top);
                let toolbar = wait(tag);
                let mut b = RECT::default();
                GetWindowRect(toolbar, &mut b);
                assert_eq!(WindowFromPoint(POINT { x: 625, y: 283 }), toolbar);
                assert_ne!(WindowFromPoint(POINT { x: 450, y: 330 }), pin);
                click(toolbar, if close { b.right - b.left - 15 } else { 72 }, 12);
                for _ in 0..80 {
                    thread::sleep(Duration::from_millis(40));
                    if find(tag).is_none() {
                        break;
                    }
                }
                assert!(find(tag).is_none());
                if !close {
                    assert_eq!(WindowFromPoint(POINT { x: 450, y: 330 }), pin);
                    thread::sleep(Duration::from_millis(150));
                }
            }
        });
        use possu_capture::pin::{self, Action as Cmd, Controls};
        struct Test(std::time::Instant);
        impl Controls for Test {
            fn focus(&mut self, _: bool) {}
            fn matches(&self, _: KeyCode, _: possu_capture::overlay::ModifiersState) -> bool {
                false
            }
            fn menu(&self) -> Option<Cmd> {
                None
            }
            fn through(&mut self, _: bool) -> bool {
                true
            }
            fn warning(&self, r: &str) {
                panic!("{r}")
            }
            fn poll(&mut self) -> Option<Cmd> {
                (self.0.elapsed() > Duration::from_secs(14)).then_some(Cmd::Close)
            }
        }
        let mut test = Test(std::time::Instant::now());
        pin::run(
            &vec![0x123456; 320 * 200],
            area(320, 300, 320, 200),
            &[Display {
                rect: area(0, 0, 1200, 900),
                dpi: 96,
            }],
            &mut test,
            session::configure_loop,
        )
        .unwrap();
        worker.join().unwrap();
        assert!(
            test.0.elapsed() < Duration::from_secs(14),
            "pin did not close on click"
        );
    }
}

#[test]
fn second_capture_activates_then_releases() {
    use cpui_desktop::{Acquired, SingleInstance};
    let id = format!("com.possu.capture.test.{}", std::process::id());
    let acquire = || SingleInstance::acquire_with(&id, ["--activate"]).unwrap();
    for _ in 0..2 {
        let Acquired::Held(owner) = acquire() else {
            panic!("stale capture owner")
        };
        assert!(matches!(acquire(), Acquired::Forwarded));
        for n in 0..100 {
            if owner.activations().next().is_some() {
                break;
            }
            assert!(n < 99, "activation was not forwarded");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[test]
fn ocr_cancel_and_empty_keep_selection() {
    let mut e = sample();
    e.state.chosen = false;
    assert_eq!(e.key(KeyCode::KeyW), None);
    e.state.chosen = true;
    let sel = e.state.sel;
    e.ocr = ocr::Status::Working(std::thread::spawn(|| {
        Ok(("discard".into(), std::time::Duration::ZERO))
    }));
    let mut s = Session::new(&mut e);
    assert!(s.input(Input::Key(KeyCode::KeyW, false)));
    assert!(s.input(Input::Key(KeyCode::Escape, false)));
    assert!(s.deadline().is_none());
    assert!(matches!(e.ocr, ocr::Status::Idle));
    e.ocr = ocr::Status::Working(std::thread::spawn(|| {
        Ok((String::new(), std::time::Duration::ZERO))
    }));
    let mut s = Session::new(&mut e);
    for _ in 0..100 {
        assert!(s.input(Input::Timeout));
        if s.deadline().unwrap() > std::time::Instant::now() + std::time::Duration::from_secs(1) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(matches!(e.ocr, ocr::Status::Notice(_)));
    assert_eq!(e.state.sel, sel);
    assert_eq!(e.state.history.marks.len(), 4);
}

#[test]
#[ignore = "runs offline inference on a single launcher row"]
fn ocr_window_narrow_selection() {
    for scale in [1, 2] {
        let mut src = Surface::software(800 * scale, 100 * scale).unwrap();
        src.pixels().fill(0xfff0f6);
        let row = area(20 * scale, 38 * scale, 760 * scale, 22 * scale);
        draw::label(&mut src, row, "Visual Studio Code", 15 * scale, 0x191c1e);
        let mut e = Editor::create(pt(0, 0), src, vec![]).unwrap();
        e.state.dpi = 96 * scale;
        e.state.sel = row;
        e.state.chosen = true;
        let ocr::Status::Working(job) = ocr::start(&mut e) else {
            panic!("OCR did not start");
        };
        let (text, elapsed) = job.join().unwrap().unwrap();
        assert!(!elapsed.is_zero());
        assert_eq!(text.replace(' ', ""), "VisualStudioCode");
        assert_eq!(e.state.sel, row);
    }
}

#[test]
#[ignore = "opens the OCR state on a synthetic isolated desktop and runs offline inference"]
fn ocr_window() {
    possu_capture::overlay::initialize(session::configure_loop).unwrap();
    ocr_scene(1);
    ocr_scene(2);
}
fn ocr_scene(scale: i32) {
    unsafe {
        let (w, h) = (1280 * scale, 1024 * scale);
        let point = |x, y| pt(x * scale / 2, y * scale / 2);
        let mut src = Surface::software(w, h).unwrap();
        src.pixels().fill(0xf8fafc);
        for (y, line) in [
            (500, "文字识别"),
            (730, "Hello 123"),
            (920, "Secret API Key"),
            (1130, "example@example.invalid"),
        ] {
            draw::label(
                &mut src,
                area(270 * scale, y * scale / 2, 740 * scale, 54 * scale),
                line,
                31 * scale,
                0x0f172a,
            );
        }
        let mut e = Editor::create(point(0, 0), src, vec![]).unwrap();
        e.state.dpi = 96 * scale;
        let owner = window(&mut e).unwrap();
        drag_to(&mut e, point(440, 360), point(2120, 1400));
        e.state.tool = Some(Tool::Mosaic);
        drag_to(&mut e, point(600, 910), point(1950, 1040));
        drag_to(&mut e, point(600, 1120), point(1950, 1260));
        e.state.tool = None;
        e.state.selected = None;
        e.motion(point(1500, 1300));
        let mut session = Session::new(&mut e);
        assert!(session.input(Input::Key(KeyCode::KeyW, false)));
        let capture = |session: &mut Session<'_>, name: &str| {
            session.redraw();
            owner.present(session.frame(), (w, h));
            if scale == 1 {
                let mut shot = backend::snapshot(owner.raw(), w, h);
                assert!(shot.rgb() == session.frame());
                shot.encode(
                    std::fs::File::create(format!("../../target/{name}-window.png")).unwrap(),
                )
                .unwrap();
            }
        };
        capture(&mut session, "ocr");
        if scale == 2 {
            e.frame
                .encode(std::fs::File::create("../../target/ocr-frame.png").unwrap())
                .unwrap();
        }
        let ocr::Status::Working(job) = std::mem::replace(&mut e.ocr, ocr::Status::Idle) else {
            panic!("OCR did not start")
        };
        let (text, elapsed) = job.join().unwrap().unwrap();
        assert!(!elapsed.is_zero());
        assert_eq!(text.replace(' ', ""), "文字识别\r\nHello123");
        e.ocr = ocr::Status::publish(&mut e, Ok((text, elapsed)), |_| Ok(()));
        let capture_selected = |e: &mut Editor, name: &str| {
            let (start, end) = e.results.as_ref().unwrap().second_line_suffix(e);
            let mut session = Session::new(e);
            for (button, p) in [
                (Button::Down, start),
                (Button::Move, end),
                (Button::Up, end),
            ] {
                assert!(session.input(Input::Pointer(button, p, None, 0)));
            }
            capture(&mut session, name);
        };
        capture_selected(&mut e, "ocr-success");
        if scale == 2 {
            e.frame
                .encode(std::fs::File::create("../../target/ocr-success-frame.png").unwrap())
                .unwrap();
        }
        // Exercise a deterministic long result independently of engine segmentation.
        let long = [
            "文字识别",
            "Hello 123",
            "会议记录",
            "项目进度与后续安排",
            "确认交付时间",
            "检查截图中的文字",
            "支持多行选择与复制",
            "保留原始换行",
            "调整选区后重新识别",
            "离线处理",
            "无需上传图片",
            "完成",
        ]
        .join("\r\n");
        e.ocr = ocr::Status::publish(
            &mut e,
            Ok((long, std::time::Duration::from_millis(1234))),
            |_| Ok(()),
        );
        capture_selected(&mut e, "ocr-long");
        if scale == 2 {
            e.frame
                .encode(std::fs::File::create("../../target/ocr-long-frame.png").unwrap())
                .unwrap();
        }
        let mut session = Session::new(&mut e);
        assert!(session.input(Input::Timeout));
        session.redraw();
        owner.present(session.frame(), (w, h));
        assert!(session.input(Input::Key(KeyCode::KeyW, false)));
        assert!(matches!(e.ocr, ocr::Status::Working(_)));
        assert!(Session::new(&mut e).input(Input::Key(KeyCode::Escape, false)));
        assert_eq!(e.state.history.marks.len(), 2);
        assert_eq!(
            e.state.sel,
            Area::between(point(440, 360), point(2120, 1400))
        );
    }
}

#[test]
fn ocr_success_keeps_selection_and_accepts_first_edit() {
    let mut e = sample();
    let sel = e.state.sel;
    let before = e.output().unwrap();
    e.ocr = ocr::Status::Copied(2);
    let mut session = Session::new(&mut e);
    assert!(session.input(Input::Timeout));
    assert!(session.deadline().is_none());
    assert!(e.state.chosen);
    assert_eq!(e.state.sel, sel);
    assert_eq!(e.output().unwrap().rgb(), before.rgb());

    e.ocr = ocr::Status::Copied(2);
    assert!(Session::new(&mut e).input(Input::Key(KeyCode::KeyA, false)));
    assert_eq!(e.state.tool, Some(Tool::Arrow));

    e.ocr = ocr::Status::Copied(2);
    let mut session = Session::new(&mut e);
    for (button, p) in [
        (Button::Down, pt(620, 405)),
        (Button::Move, pt(740, 475)),
        (Button::Up, pt(740, 475)),
    ] {
        assert!(session.input(Input::Pointer(button, p, None, 0)));
    }
    assert_eq!(e.state.history.marks.len(), 5);
    assert_eq!(e.state.history.marks[4].tool, Tool::Arrow);
    e.state.history.undo();
    assert_eq!(e.output().unwrap().rgb(), before.rgb());
    e.ocr = ocr::Status::Copied(2);
    let mut session = Session::new(&mut e);
    for (button, p) in [
        (Button::Down, pt(sel.l, sel.t)),
        (Button::Move, pt(sel.l - 20, sel.t - 10)),
        (Button::Up, pt(sel.l - 20, sel.t - 10)),
    ] {
        assert!(session.input(Input::Pointer(button, p, None, 0)));
    }
    assert_eq!(
        e.state.sel,
        Area {
            l: sel.l - 20,
            t: sel.t - 10,
            ..sel
        }
    );
    assert_eq!(e.state.history.marks.len(), 4);
}

#[test]
#[ignore = "replays deterministic mouse handwriting in an isolated capture window"]
fn stitch_mouse_ink() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut src = Surface::software(1280, 1024).unwrap();
        src.pixels().fill(0xffffff);
        let mut e = Editor::create(pt(0, 0), src, vec![]).unwrap();
        let owner = window(&mut e).unwrap();
        e.state.sel = area(260, 300, 760, 300);
        e.state.chosen = true;
        e.state.tool = Some(Tool::Pen);
        // Same repeatable mouse wobble on dots, turns, diagonals and a loop.
        let mut sample = 0;
        for path in [
            &[(119, 43), (134, 49), (147, 59)][..],
            &[
                (92, 92),
                (125, 87),
                (146, 86),
                (145, 150),
                (144, 232),
                (139, 238),
                (117, 222),
            ],
            &[
                (46, 136),
                (105, 129),
                (95, 154),
                (76, 180),
                (54, 202),
                (29, 220),
            ],
            &[(220, 91), (199, 112), (169, 134)],
            &[(146, 116), (166, 151), (193, 184), (223, 207), (250, 219)],
            &[(303, 80), (310, 209)],
            &[(305, 81), (454, 73), (444, 201)],
            &[(310, 202), (447, 197)],
            &[
                (515, 161),
                (528, 180),
                (550, 182),
                (587, 146),
                (610, 107),
                (616, 71),
                (604, 60),
                (587, 72),
                (574, 109),
                (569, 156),
                (584, 199),
                (610, 222),
                (646, 216),
                (685, 187),
                (719, 144),
            ],
        ] {
            let point = |(x, y)| pt(260 + x, 300 + y);
            e.motion(point(path[0]));
            e.input = Default::default();
            e.press();
            for pair in path.windows(2) {
                let (a, b) = (point(pair[0]), point(pair[1]));
                let n = (a.x - b.x).abs().max((a.y - b.y).abs()) / 2;
                for i in 1..=n {
                    sample += 1;
                    e.input.time_ms += [4, 7, 6, 9, 5][sample % 5];
                    let jitter = if i == n {
                        0
                    } else {
                        [0, 1, 2, 0, -1, -2, -1, 1, -1, 0, 1][sample % 11]
                    };
                    e.motion(pt(
                        a.x + (b.x - a.x) * i / n + jitter,
                        a.y + (b.y - a.y) * i / n - jitter,
                    ));
                }
            }
            e.release();
        }
        assert_eq!(e.state.history.marks.len(), 9);
        e.motion(pt(120, 120));
        assert!(e.render(true));
        owner.present(e.frame.rgb(), (1280, 1024));
        let mut shot = backend::snapshot(owner.raw(), 1280, 1024);
        assert_eq!(shot.pixels(), e.frame.pixels());
        shot.encode(std::fs::File::create("../../target/mouse-ink-window.png").unwrap())
            .unwrap();
        e.output()
            .unwrap()
            .encode(std::fs::File::create("../../target/mouse-ink.png").unwrap())
            .unwrap();
    }
}

fn mosaic_gesture(e: &mut Editor) {
    e.motion(pt(590, 656));
    e.press();
    for p in [
        pt(635, 653),
        pt(702, 658),
        pt(757, 653),
        pt(795, 657),
        pt(848, 655),
    ] {
        e.motion(p);
    }
    e.release();
}

#[test]
fn mosaic_modes_and_history() {
    let mut e = sample();
    e.key(KeyCode::KeyM);
    assert!(!e.state.mosaic_brush);
    let before = e.output().unwrap();
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        for i in [1, 2, 4, 3, 0] {
            let cell = draw::mosaic_cells(&e, bars(&e).1)[i];
            e.motion(pt(cell.l + cell.w() / 2, cell.t + cell.h() / 2));
            e.press();
            e.release();
            assert_eq!(e.state.mosaic_brush, i != 0);
            if i >= 2 {
                assert_eq!(e.state.mosaic_width, 2 * (i as i32 - 1));
            }
        }
    }
    e.state.dpi = 96;
    e.key(KeyCode::KeyM);
    assert!(e.state.mosaic_brush);
    mosaic_gesture(&mut e);
    assert_eq!(e.state.history.marks.len(), 5);
    let after = e.output().unwrap();
    assert!(before.rgb() != after.rgb());
    e.state.history.undo();
    assert!(e.output().unwrap().rgb() == before.rgb());
    e.state.history.redo();
    assert!(e.output().unwrap().rgb() == after.rgb());
    e.key(KeyCode::KeyV);
    e.motion(pt(700, 656));
    e.press();
    e.release();
    assert_eq!(e.state.selected, Some(4));
    e.key(KeyCode::Delete);
    assert!(e.output().unwrap().rgb() == before.rgb());
}

#[test]
#[ignore = "real Windows capture editor for the two mosaic modes"]
fn stitch_mosaic() {
    unsafe {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        let mut e = sample();
        let owner = window(&mut e).unwrap();
        for name in ["rect", "brush"] {
            e.key(KeyCode::KeyM);
            if name == "brush" {
                mosaic_gesture(&mut e);
            }
            e.motion(pt(873, 655));
            assert!(e.render(true));
            owner.present(e.frame.rgb(), (1280, 1024));
            let mut shot = backend::snapshot(owner.raw(), 1280, 1024);
            assert!(shot.pixels() == e.frame.pixels());
            shot.encode(std::fs::File::create(format!("../../target/mosaic-{name}.png")).unwrap())
                .unwrap();
            e.output()
                .unwrap()
                .encode(
                    std::fs::File::create(format!("../../target/mosaic-{name}-export.png"))
                        .unwrap(),
                )
                .unwrap();
        }
    }
}
