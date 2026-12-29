use super::*;

pub(super) fn sample() -> Editor {
    unsafe {
        let mut src = Surface::new(1280, 1024).unwrap();
        src.pixels().fill(0xf8fafc);
        let dc = src.dc;
        let panel = |a, c| draw::shape(dc, a, 12, 0xe2e8f0, 1, Some(c));
        // Keep the simulated external application identical across typography changes.
        // Only the editor drawn over this source uses Possu's bundled UI fonts.
        let source_label = |a, s: &str, n, color| {
            let font = draw::create_font(n, 500, windows_sys::w!("Microsoft YaHei UI"));
            draw::label_with_font(dc, a, s, font, color);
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
        let mut e =
            Editor::create(pt(0, 0), src, vec![(null_mut(), area(50, 60, 1180, 900))]).unwrap();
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
    let mut image = unsafe { e.output().unwrap() };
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
    let mut clear = unsafe { e.output().unwrap() };
    assert_ne!(
        image.pixels()[355 * 840..390 * 840],
        clear.pixels()[355 * 840..390 * 840]
    );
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
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        e.state.tool = None;
        e.motion(pt(400, 400));
        e.press();
        e.release();
        let bar = bars(&e).0;
        e.motion(pt(bar.l + 70, bar.t + 16));
        e.render(true);
        present(hwnd, &e.frame, 1280, 1024);
        let mut shot = Surface::new(1280, 1024).unwrap();
        let dc = GetDC(hwnd);
        assert_ne!(BitBlt(shot.dc, 0, 0, 1280, 1024, dc, 0, 0, SRCCOPY), 0);
        ReleaseDC(hwnd, dc);
        shot.encode(std::fs::File::create("../../target/capture-test.png").unwrap())
            .unwrap();
        SetTimer(hwnd, 1, 3500, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.wParam == 1 {
                break;
            }
            if msg.message == WM_PAINT {
                present(hwnd, &e.frame, 1280, 1024)
            } else {
                DispatchMessageW(&msg);
            }
        }
        // Simulate a pin and a right-click close on this window only.
        KillTimer(hwnd, 1);
        // Keep physical modifiers out of the synthetic key event. A queued
        // cancel ensures a rejected shortcut fails the test instead of hanging.
        let mut previous = [0; 256];
        assert_ne!(GetKeyboardState(previous.as_mut_ptr()), 0);
        assert_ne!(SetKeyboardState([0u8; 256].as_ptr()), 0);
        assert_ne!(PostMessageW(hwnd, WM_KEYDOWN, VK_F3 as _, 0), 0);
        assert_ne!(PostMessageW(hwnd, WM_RBUTTONUP, 0, 0), 0);
        let image = edit(hwnd, &mut e).unwrap();
        assert_eq!((image.w, image.h), (840, 520));
        pin(hwnd, image, pt(280, 226));
        assert_ne!(SetKeyboardState(previous.as_ptr()), 0);
        DestroyWindow(hwnd);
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
    let mut first = unsafe { e.output().unwrap() };
    let bar = bars(&e).0;
    e.motion(pt(bar.l + 8, bar.t + 12));
    e.press();
    e.motion(pt(420, 200));
    e.release();
    assert_eq!(bars(&e).0.l, 412);
    unsafe {
        e.render(true);
    }
    let mut second = unsafe { e.output().unwrap() };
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
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
        let hwnd = window(&mut e).unwrap();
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
        assert_eq!(bar, area(420, 1648, 1700, 80));
        if picker {
            let opts = bars(&e).1;
            let button = pt(opts.r - e.state.px(19), opts.t + e.state.px(16));
            drag_to(&mut e, button, button);
            for k in b"2563EB" {
                e.key(*k as u16);
            }
            assert_eq!(e.state.history.marks[4].color, COLORS[1]);
        }
        if scene == Some(Tool::Number) {
            e.state.apply_property(false, COLORS[1]);
            e.motion(pt(1340, 1100));
        } else if scene == Some(Tool::Text) {
            e.state.apply_property(false, COLORS[1]);
            let start = pt(694, 1270);
            e.key(VK_T);
            drag_to(&mut e, start, start);
            enter_text(&mut e, "检查文字");
            e.key(VK_RETURN);
            e.key(VK_V);
            let inside = pt(start.x + 24, start.y + 20);
            drag_to(&mut e, inside, inside);
            assert_eq!(e.state.selected, Some(5));
            assert_eq!(e.key(VK_RETURN), None);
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
        present(hwnd, &e.frame, w, h);
        // Full native backing buffer is also available for smaller physical monitors.
        e.frame
            .encode(std::fs::File::create("../../target/capture-frame.png").unwrap())
            .unwrap();
        let mut shot = Surface::new(w, h).unwrap();
        // Ask the live test HWND to print its full client, including rows not
        // visible on a short monitor. This never reads other applications.
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
        let printed = SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        assert_ne!(printed, 0);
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
            e.key(VK_ESCAPE);
        }
        e.motion(pt(bar.l + 730, bar.t + 40));
        assert_eq!(e.press(), None);
        assert_eq!(e.state.tool, Some(Tool::Number));
        let image = e.output().unwrap();
        assert_eq!((image.w, image.h), (1680, 1040));
        DestroyWindow(hwnd);
    }
}

#[test]
fn scaled_hit_targets() {
    let mut e = sample();
    // Provide a monitor wide enough to hit the entire toolbar at 200%.
    let mut wide =
        unsafe { Editor::create(pt(0, 0), Surface::new(1920, 1080).unwrap(), vec![]).unwrap() };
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
        assert_eq!(e.key(VK_G), Some(Action::Record));
        for (i, x) in [555, 591, 638, 674, 710, 789].into_iter().enumerate() {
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
    e.key(b'V' as u16);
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
    e.key(VK_BACK);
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
                assert!(unsafe { e.render(true) });
                let mut image = unsafe { e.output().unwrap() };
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
            e.key(VK_6);
            e.key(VK_RETURN);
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
        unsafe { draw::annotations(&mut frame, sel, &history, Some(&mark), None, None) };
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
        unsafe { draw::annotations(&mut frame, sel, &history, None, None, None) };
        assert!(preview == frame.pixels());
    }
}

#[test]
fn palette_centers_are_exact_and_edges_are_smooth() {
    let mut e = sample();
    for dpi in [96, 120, 144, 192] {
        e.state.dpi = dpi;
        assert!(unsafe { e.render(true) });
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
    assert_eq!(e.key(VK_ESCAPE), None);
    assert_eq!(e.state.history.marks[1].color, COLORS[0]);
    drag_to(&mut e, p, p);
    for k in b"BC23AD" {
        assert_eq!(e.key(*k as u16), None);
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
        e.key(VK_1);
        e.key(VK_3);
        e.key(VK_UP);
        assert_eq!(e.key(VK_RETURN), None);
        assert_eq!(e.state.arrow_width, 14);
        drag_to(&mut e, at, at);
        e.key(VK_9);
        e.key(VK_9);
        assert_eq!(e.state.arrow_width, 24);
        e.key(VK_ESCAPE);
        assert_eq!(e.state.arrow_width, 14);
        let opts = bars(&e).1;
        let p = pt(opts.r - 19, opts.t + 16);
        drag_to(&mut e, p, p);
        for k in b"ABC123" {
            e.key(*k as u16);
        }
        e.key(VK_RETURN);
        drag_to(&mut e, pt(555, 376), pt(892, 450));
        let mark = e.state.history.marks.last().unwrap();
        assert_eq!((mark.color, mark.width), (0xabc123, 14));
        assert!(unsafe { e.render(true) });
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
        for k in [VK_2, VK_4, VK_TAB] {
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
        assert!(unsafe { e.render(true) });
        e.key(VK_ESCAPE);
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
        for k in b"2563EB" {
            e.key(*k as u16);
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
        for k in b"2563EB" {
            e.key(*k as u16);
        }
        let plane = e.state.edit.as_ref().unwrap().plane();
        for (x, y) in [(25, 33), (70, 82), (41, 51)] {
            let p = pt(plane.l + plane.w() * x / 100, plane.t + plane.h() * y / 100);
            assert!(unsafe { e.render(true) });
            let i = (p.y * e.frame.w + p.x) as usize;
            let pixel = e.frame.pixels()[i] & 0xffffff;
            drag_to(&mut e, p, p);
            assert_eq!(e.state.property(false), pixel, "DPI {dpi}, point {p:?}");
            assert_eq!(e.state.edit.as_ref().unwrap().value(), Some(pixel));
        }
        e.key(VK_ESCAPE);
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
            for key in [VK_2, VK_3, VK_RETURN] {
                e.key(key);
            }
            for (row, expected) in [(y - 1, 24), (y, 23)] {
                let click = pt(x, row);
                drag_to(&mut e, click, click);
                assert_eq!(e.state.history.marks[4].width, expected);
                assert!(unsafe { e.render(true) });
            }
        }
        let m = &e.state.history.marks[4];
        let inside = pt(m.start.x, m.start.y - m.radius() + e.state.px(2));
        let color = m.color;
        let index = (inside.y * e.frame.w + inside.x) as usize;
        assert_eq!(e.frame.pixels()[index] & 0xffffff, color);
        assert!(unsafe { e.render(false) });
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
            for k in [VK_1, VK_2, VK_RETURN] {
                e.key(k);
            }
            assert_eq!(
                (e.state.shape_width, e.state.arrow_width, e.state.width),
                (12, 2, 2)
            );
            drag_to(&mut e, pt(580, 395), pt(820, 555));
            assert_eq!(e.state.history.marks[4].width, 12);
            e.key(b'V' as u16);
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
            e.key(VK_9);
            e.key(VK_9);
            assert_eq!(e.state.property(true), 24);
            e.key(VK_ESCAPE);
            assert_eq!(e.state.property(true), 13);
            let color = pt(popup.l + e.state.px(18), popup.t + e.state.px(18));
            drag_to(&mut e, color, color);
            for k in b"ABC123" {
                e.key(*k as u16);
            }
            e.key(VK_RETURN);
            assert_eq!(e.state.property(false), 0xabc123);
            let mut image = unsafe { e.output().unwrap() };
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

#[test]
#[ignore = "opens a white-on-white pin on a synthetic desktop"]
fn stitch_pin() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        let mut image = Surface::new(1680, 1040).unwrap();
        image.pixels().fill(0xffffff);
        pinned::check_pin(hwnd, image);
        DestroyWindow(hwnd);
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
    e.key(VK_T);
    drag_to(&mut e, p, p);
    enter_text(&mut e, "原文字👩‍💻");
    e.key(VK_RETURN);
    e.key(VK_R);
    drag_to(&mut e, pt(850, 510), pt(922, 620));
    e.key(VK_V);
    let inside = pt(661, 491);
    drag_to(&mut e, inside, inside);
    assert_eq!(e.state.selected, Some(4));
    assert_eq!(e.key(VK_RETURN), None);
    assert!(e.state.typing());
    e.key(VK_BACK);
    assert_eq!(e.state.history.marks[4].text, "原文字");
    e.key(VK_HOME);
    e.key(VK_DELETE);
    e.key(VK_RIGHT);
    enter_text(&mut e, "本");
    e.key(VK_END);
    enter_text(&mut e, "🚀");
    let size = e.size_box().unwrap();
    let step = pt(size.r - 9, size.t + 6);
    drag_to(&mut e, step, step);
    e.state.apply_property(false, 0x123456);
    assert!(unsafe { e.render(true) });
    assert_eq!(e.key(VK_RETURN), None);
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
    assert_eq!(e.key(VK_ESCAPE), None);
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
        e.key(VK_T);
        drag_to(&mut e, p, p);
        enter_text(&mut e, "修改这里");
        e.key(VK_RETURN);
        let mut before = unsafe { e.output().unwrap() };
        let a = e.mark_bounds(&e.state.history.marks[4]);
        let near = pt(a.l + 2, a.t + a.h() / 2);
        drag_to(&mut e, near, near);
        assert!(e.state.typing());
        let mut unchanged = unsafe { e.output().unwrap() };
        assert!(before.pixels() == unchanged.pixels());
        e.key(VK_V);
        drag_to(&mut e, near, near);
        drag_to(&mut e, near, near);
        assert!(e.state.typing());
        let end = pt(a.r, near.y);
        drag_to(&mut e, near, end);
        assert!(unsafe { e.render(true) });
        enter_text(&mut e, "替换");
        let blank = pt(760, 568);
        drag_to(&mut e, blank, blank);
        assert!(!e.state.typing());
        assert_eq!(e.state.history.marks[4].text, "替换");
        drag_to(&mut e, near, near);
        e.key(VK_RETURN);
        e.key(VK_BACK);
        e.key(VK_BACK);
        e.key(VK_RETURN);
        assert_eq!(e.state.history.marks.len(), 4);
        e.state.history.undo();
        assert_eq!(e.state.history.marks[4].text, "替换");
        e.state.history.undo();
        assert_eq!(e.state.history.marks[4].text, "修改这里");
    }
}

#[test]
#[ignore = "dispatches a text double-click and committed IME characters in a real Windows editor"]
fn text_window_input() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        let mut previous = [0; 256];
        assert_ne!(GetKeyboardState(previous.as_mut_ptr()), 0);
        assert_ne!(SetKeyboardState([0u8; 256].as_ptr()), 0);
        let mut mark = Mark::new(Tool::Text, pt(620, 470), COLORS[1], 20);
        mark.text = "原文字".into();
        e.state.history.commit(mark);
        e.state.tool = None;
        let post = |message, w, l| assert_ne!(PostMessageW(hwnd, message, w, l), 0);
        for event in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
            post(event, 0, (480 << 16) | 645);
        }
        post(WM_KEYDOWN, VK_END as _, 0);
        post(WM_KEYDOWN, VK_BACK as _, 0);
        SendMessageW(hwnd, WM_IME_CHAR, '稿' as usize, 0);
        post(WM_KEYDOWN, VK_RETURN as _, 0);
        post(WM_KEYDOWN, VK_F3 as _, 0);
        post(WM_DISPLAYCHANGE, 0, 0);
        let result = edit(hwnd, &mut e);
        SetKeyboardState(previous.as_ptr());
        DestroyWindow(hwnd);
        assert!(result.is_some());
        assert_eq!(e.state.history.marks[4].text, "原文稿");
        e.state.history.undo();
        assert_eq!(e.state.history.marks[4].text, "原文字");
    }
}

#[test]
fn plain_step_never_draws_a_leader() {
    for dpi in [96, 120, 144, 192] {
        let mut e = sample();
        e.state.dpi = dpi;
        e.key(VK_N);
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
            assert!(unsafe { e.render(true) });
            e.release();
            let m = &e.state.history.marks[4];
            assert_eq!((m.start, m.end), (center, center));
            assert!(!m.has_leader());
            let mut actual = unsafe { e.output().unwrap() };
            e.state.history.undo();
            drag_to(&mut e, center, center);
            let mut expected = unsafe { e.output().unwrap() };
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
        e.key(VK_N);
        let center = pt(680, 460);
        drag_to(&mut e, center, center);
        e.key(VK_V);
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
        e.key(VK_N);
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
    e.key(b'H' as _);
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
    e.key(b'V' as _);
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
    for key in *b"PB" {
        e.key(key as _);
        assert_eq!(e.state.tool, Some(Tool::Pen));
        assert_eq!(e.state.active_color(), 0x1e1b2e);
    }
}

#[test]
#[ignore = "opens the synthetic capture window for brush verification"]
fn stitch_brushes() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        for (tool, name) in [
            (Tool::Highlighter, "marker"),
            (Tool::Pen, "pen"),
            (Tool::Eraser, "eraser"),
        ] {
            if tool == Tool::Eraser {
                e.key(b'E' as _);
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
            present(hwnd, &e.frame, 1280, 1024);
            let mut shot = Surface::new(1280, 1024).unwrap();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
            assert_ne!(
                SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize),
                0
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            assert_eq!(shot.pixels(), e.frame.pixels());
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        DestroyWindow(hwnd);
    }
}

#[test]
fn eraser_controls_and_output() {
    let mut e = sample();
    let original = unsafe { e.output().unwrap().pixels().to_vec() };
    e.key(b'E' as _);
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
    assert!(unsafe { e.output().unwrap().pixels() == original });
    e.state.tool = Some(Tool::Highlighter);
    drag_to(&mut e, pt(410, 532), pt(570, 532));
    e.key(b'E' as _);
    e.motion(pt(470, 532));
    assert_eq!(e.cursor_kind(), cursor::Kind::Eraser);
    e.press();
    e.release();
    let mut out = unsafe { e.output().unwrap() };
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
    assert_eq!(e.sample_key(VK_RETURN, true), Some(Action::CopySample));
    assert_eq!(e.state.history.marks[0].color, old);
    e.key(VK_ESCAPE);
    assert!(e.sampler.is_none());
    e.key(VK_I);
    e.confirm_sample(false);
    assert_eq!(e.state.history.marks[0].color, color);
    e.state.history.undo();
    assert_eq!(e.state.history.marks[0].color, old);
    e.state.selected = None;
    e.state.tool = Some(Tool::Highlighter);
    e.key(VK_I);
    e.motion(pt(325, 352));
    let original = e.source.sample(e.state.cursor).unwrap();
    e.sample_key(VK_SPACE, false);
    assert_eq!(e.state.highlight.color, original);
    assert_eq!(e.state.tool, Some(Tool::Highlighter));
}

#[test]
fn standalone_sampler_edges_and_confirmation() {
    let mut e = sample();
    e.state.chosen = false;
    e.sampler = Some(Sampler::Standalone);
    e.motion(pt(1279, 1023));
    e.sample_key(VK_RIGHT, false);
    e.sample_key(VK_DOWN, true);
    assert_eq!(e.state.cursor, pt(1279, 1023));
    e.sample_key(VK_LEFT, true);
    e.sample_key(VK_UP, false);
    assert_eq!(e.state.cursor, pt(1269, 1022));
    for p in [pt(0, 0), pt(1279, 1023), pt(2, 1023), pt(1279, 0)] {
        e.motion(p);
        assert!(unsafe { e.render(true) });
        assert_eq!(e.frame.sample(p), e.source.sample(p));
    }
    assert_eq!(e.press(), Some(Action::Color));
    assert_eq!(e.key(VK_RETURN), Some(Action::Color));
    assert_eq!(e.key(VK_ESCAPE), Some(Action::Cancel));
}

#[test]
#[ignore]
fn stitch_samplers() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        for (mode, name) in [
            (Sampler::Editor, "eyedropper"),
            (Sampler::Standalone, "sampler"),
        ] {
            e.sampler = Some(mode);
            e.motion(pt(958, 265));
            assert!(e.render(true));
            present(hwnd, &e.frame, 1280, 1024);
            let mut shot = Surface::new(1280, 1024).unwrap();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
            assert_ne!(
                SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize),
                0
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            assert_eq!(shot.pixels(), e.frame.pixels());
            assert_eq!(shot.sample(pt(1038, 345)), e.source.sample(e.state.cursor));
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        DestroyWindow(hwnd);
    }
}

#[test]
fn ruler_overlay_has_no_export_or_history_effect() {
    let mut e = sample();
    let image = unsafe { e.output().unwrap().pixels().to_vec() };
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
    assert_eq!(e.ruler_key(VK_C, true, false), Some(Action::CopyDistance));
    e.ruler_key(VK_RIGHT, false, true);
    e.ruler_key(VK_UP, false, false);
    assert_eq!(
        e.ruler.as_ref().unwrap().measurement.unwrap().end,
        pt(610, 444)
    );
    assert!(unsafe { e.render(true) });
    assert!(unsafe { e.output().unwrap().pixels() == image });
    assert_eq!(e.key(VK_R), None);
    assert!(e.ruler.as_ref().unwrap().measurement.is_none());
    assert_eq!(e.key(VK_ESCAPE), None);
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
        assert!(unsafe { e.render(true) });
    }
    assert_eq!(e.key(VK_ESCAPE), Some(Action::Cancel));
}

#[test]
#[ignore]
fn stitch_ruler() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        let hwnd = window(&mut e).unwrap();
        for name in ["measure", "ruler"] {
            if name == "measure" {
                e.key(VK_D);
            } else {
                e.state.chosen = false;
                e.ruler = Some(Ruler::default());
            }
            drag_to(&mut e, pt(310, 335), pt(558, 481));
            assert!(e.render(true));
            present(hwnd, &e.frame, 1280, 1024);
            let mut shot = Surface::new(1280, 1024).unwrap();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, e.frame.dc as isize);
            assert_ne!(
                SendMessageW(hwnd, WM_PRINTCLIENT, shot.dc as usize, PRF_CLIENT as isize),
                0
            );
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            assert_eq!(shot.pixels(), e.frame.pixels());
            shot.encode(
                std::fs::File::create(format!("../../target/capture-{name}-client.png")).unwrap(),
            )
            .unwrap();
        }
        DestroyWindow(hwnd);
    }
}

#[test]
fn frozen_pointer_export() {
    unsafe {
        let mut e = sample();
        let mut plain = e.output().unwrap();
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        let point = pt(940, 560);
        e.pointer = cursor::Snapshot::copy(cursor, point);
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
        e.pointer = cursor::Snapshot::copy(cursor, pt(e.state.sel.l - 1, 560));
        assert_eq!(plain.pixels(), e.output().unwrap().pixels());
        e.pointer = cursor::Snapshot::copy(cursor, point);
        e.show_pointer = false;
        assert_eq!(plain.pixels(), e.output().unwrap().pixels());
    }
}

#[test]
#[ignore = "shows the synthetic selection with a frozen Windows pointer"]
fn frozen_pointer_window() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut e = sample();
        e.pointer = cursor::Snapshot::copy(LoadCursorW(null_mut(), IDC_ARROW), pt(940, 560));
        let hwnd = window(&mut e).unwrap();
        e.motion(pt(411, 400));
        for (show, name) in [(false, "off"), (true, "on"), (false, "restored")] {
            e.show_pointer = show;
            assert!(e.render(true));
            present(hwnd, &e.frame, 1280, 1024);
            let mut shot = Surface::new(1280, 1024).unwrap();
            let dc = GetDC(hwnd);
            assert_ne!(BitBlt(shot.dc, 0, 0, 1280, 1024, dc, 0, 0, SRCCOPY), 0);
            ReleaseDC(hwnd, dc);
            shot.encode(std::fs::File::create(format!("../../target/ptr-{name}.png")).unwrap())
                .unwrap();
        }
        PostMessageW(hwnd, crate::pins::ENABLE, 0, 0);
        PostMessageW(hwnd, WM_RBUTTONUP, 0, 0);
        edit(hwnd, &mut e);
        assert!(e.show_pointer);
        DestroyWindow(hwnd);
    }
}
