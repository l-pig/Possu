//! Snapshot native geometry alongside the pixel capture. No window handles
//! are needed for selection once the editor is visible.
use super::*;
use std::collections::HashMap;
use winsafe::{HWND, co};

fn bounds(window: &HWND) -> Option<Area> {
    let r = window.GetWindowRect().ok()?;
    (r.right > r.left && r.bottom > r.top).then_some(Area {
        l: r.left,
        t: r.top,
        r: r.right,
        b: r.bottom,
    })
}

fn client_bounds(window: &HWND) -> Option<Area> {
    let r = window.ClientToScreenRc(window.GetClientRect().ok()?).ok()?;
    Some(Area::between(pt(r.left, r.top), pt(r.right, r.bottom)))
}

fn snapshot_children(window: &HWND, tree: &mut SnapWindow) {
    let mut clients = HashMap::new();
    window.EnumChildWindows(|child| {
        if child.IsWindowVisible()
            && child.style_ex() & co::WS_EX::TRANSPARENT == co::WS_EX::default()
            && let Some(parent) = child.GetAncestor(co::GA::PARENT)
            && let Some(rect) = bounds(&child)
        {
            // A child extending past the client area cannot be
            // hit on the parent's caption or resize border.
            let id = parent.ptr() as usize;
            if let Some(client) = clients.entry(id).or_insert_with(|| client_bounds(&parent)) {
                let visible = Area::between(
                    client.clamp(pt(rect.l, rect.t)),
                    client.clamp(pt(rect.r, rect.b)),
                );
                if visible.l < visible.r && visible.t < visible.b {
                    tree.add(id, child.ptr() as usize, visible);
                }
            }
        }
        true
    });
}

pub(crate) fn snapshot() -> Vec<SnapWindow> {
    let mut windows = Vec::new();
    let _ = winsafe::EnumWindows(|window| {
        if window.IsWindowVisible()
            && !window.IsIconic()
            && let Some(rect) = bounds(&window)
        {
            let mut target = SnapWindow::new(window.ptr() as usize, rect);
            // A completely occluded window can still be a scroll target.
            // Keep its ID but skip controls that cannot win a hover hit.
            if !windows.iter().any(|front: &SnapWindow| {
                front.contains(pt(rect.l, rect.t)) && front.contains(pt(rect.r - 1, rect.b - 1))
            }) {
                snapshot_children(&window, &mut target);
            }
            windows.push(target);
        }
        true
    });
    windows
}

#[cfg(test)]
mod tests {
    use crate::native::*;
    #[test]
    #[ignore = "isolated Windows desktop with layered control fixtures"]
    fn live_window_snap() {
        possu_capture::overlay::initialize(session::configure_loop).unwrap();
        unsafe {
            let make = |parent: HWND, rect: Area, extra, visible| {
                let (style, ex) = if parent.is_null() {
                    (
                        WS_POPUP,
                        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    )
                } else {
                    (WS_CHILD, 0)
                };
                let hwnd = CreateWindowExW(
                    ex | extra,
                    windows_sys::w!("BUTTON"),
                    null(),
                    style,
                    rect.l,
                    rect.t,
                    rect.w(),
                    rect.h(),
                    parent,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                assert!(!hwnd.is_null());
                if visible {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                hwnd
            };
            let root = make(null_mut(), area(100, 120, 400, 260), 0, true);
            let panel = make(root, area(40, 30, 240, 180), 0, true);
            let child = make(panel, area(100, 20, 180, 80), 0, true);
            let transparent = make(panel, area(10, 10, 70, 40), WS_EX_TRANSPARENT, true);
            let hidden = make(panel, area(10, 70, 70, 40), 0, false);
            let bordered = make(root, area(300, 120, 80, 90), WS_EX_CLIENTEDGE, true);
            make(bordered, area(-8, -8, 40, 40), 0, true);
            let cover = make(null_mut(), area(110, 125, 50, 50), 0, true);
            let mut editor = Editor::create(
                pt(80, 100),
                Surface::software(500, 320).unwrap(),
                std::thread::spawn(super::snapshot).join().unwrap(),
            )
            .unwrap();
            // Destroy the control *before* the first pointer event.
            DestroyWindow(child);
            let mut hover = |x, y| {
                editor.state.cursor = pt(x, y);
                editor.hover();
                editor.state.sel
            };
            assert_eq!(hover(40, 40), area(30, 25, 50, 50));
            assert_eq!(hover(385, 230), area(20, 20, 400, 260));
            assert_eq!(hover(280, 100), area(160, 70, 140, 80));
            assert_eq!(hover(80, 75), area(60, 50, 240, 180));
            assert_eq!(hover(80, 140), area(60, 50, 240, 180));
            assert_eq!(hover(320, 150), area(320, 140, 80, 90));
            assert!(hover(335, 155).w() < 40);
            assert_eq!(hover(280, 100), area(160, 70, 140, 80));
            let fresh = super::snapshot();
            let target = fresh
                .iter()
                .find(|window| window.id() == root as usize)
                .unwrap();
            assert_eq!(
                target.selection(pt(360, 200), pt(80, 100), area(0, 0, 500, 320)),
                area(60, 50, 240, 180)
            );
            DestroyWindow(hidden);
            DestroyWindow(transparent);
            DestroyWindow(cover);
            ShowWindow(root, SW_MINIMIZE);
            assert!(!super::snapshot().iter().any(|w| w.id() == root as usize));
            DestroyWindow(root);

            let grid = make(null_mut(), area(100, 120, 400, 260), 0, true);
            for i in 0..500 {
                make(grid, area(i % 25 * 16, i / 25 * 13, 16, 13), 0, true);
            }
            let start = std::time::Instant::now();
            editor.windows = std::thread::spawn(super::snapshot).join().unwrap();
            let capture_time = start.elapsed();
            DestroyWindow(grid);
            let start = std::time::Instant::now();
            for i in 0..500 {
                let (x, y) = (20 + i % 25 * 16, 20 + i / 25 * 13);
                editor.state.cursor = pt(x + 1, y + 1);
                editor.hover();
                assert_eq!(editor.state.sel, area(x, y, 16, 13));
            }
            println!(
                "500 controls, snapshot {capture_time:?}, 500 hover checks {:?}",
                start.elapsed()
            );
        }
    }
}
