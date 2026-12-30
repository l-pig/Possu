//! Windows integration for the shared modal host.
pub(super) mod snap;
use super::*;
use possu_capture::modal::Icon;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winsafe::prelude::Handle;

/// Resolve the actual child under a physical screen point. Bounding boxes
/// alone cannot detect occlusion, transparent windows or nested controls.
pub(super) fn hit_at(p: Point, origin: Point) -> Option<possu_capture::scroll::Hit> {
    use winsafe::co;
    let pane = winsafe::HWND::WindowFromPoint(winsafe::POINT {
        x: p.x.checked_add(origin.x)?,
        y: p.y.checked_add(origin.y)?,
    })?;
    let root = pane.GetAncestor(co::GA::ROOT)?;
    Some(possu_capture::scroll::Hit {
        window: root.ptr() as usize,
        pane: pane.ptr() as usize,
    })
}

type WindowHandle = *mut std::ffi::c_void;

pub(super) trait Raw {
    fn raw(&self) -> WindowHandle;
}
impl Raw for ToolWindow {
    fn raw(&self) -> WindowHandle {
        let RawWindowHandle::Win32(handle) =
            self.window().window_handle().expect("live window").as_raw()
        else {
            unreachable!()
        };
        handle.hwnd.get() as WindowHandle
    }
}

// Only borrow the handle while the owning winit window is alive.
fn native_window(window: &ToolWindow) -> winsafe::HWND {
    unsafe { winsafe::HWND::from_ptr(window.raw()) }
}

pub(super) fn excluded_from_capture(window: &ToolWindow) -> bool {
    // winit's setter has no result. Check the composited, layered window
    // before allowing the first frame into the encoder.
    native_window(window).GetWindowDisplayAffinity() == Ok(winsafe::co::WDA::EXCLUDEFROMCAPTURE)
}

pub(super) fn style_controls(window: &ToolWindow, alpha: u8) -> bool {
    use winsafe::{
        COLORREF,
        co::{LWA, WS, WS_EX},
    };
    let hwnd = native_window(window);
    // Remove winit's snap caption so it cannot appear when focus leaves.
    hwnd.set_style((hwnd.style() & !WS::OVERLAPPEDWINDOW) | WS::POPUP);
    hwnd.set_style_ex((hwnd.style_ex() & !WS_EX::WINDOWEDGE) | WS_EX::LAYERED);
    hwnd.SetLayeredWindowAttributes(
        COLORREF::from_rgb(255, 255, 255),
        alpha,
        LWA::ALPHA | LWA::COLORKEY,
    )
    .is_ok()
}

pub(super) fn border_opacity(window: &ToolWindow, alpha: u8) -> bool {
    use winsafe::co::{LWA, WS_EX};
    let hwnd = native_window(window);
    // A focus transfer can reset the editor's click-through style.
    let current = hwnd.style_ex();
    let required = WS_EX::LAYERED | WS_EX::TRANSPARENT;
    if current & required != required {
        hwnd.set_style_ex(current | required);
    }
    hwnd.SetLayeredWindowAttributes(Default::default(), alpha, LWA::ALPHA)
        .is_ok()
}

fn preview_icons(dpi: u32) -> Option<(Icon, Icon)> {
    let load = |logical: u32| {
        let size = (logical * dpi + 48) / 96;
        let ico = possu_core::asset!("assets/possu.ico");
        let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        let png = ico[6..]
            .as_chunks::<16>()
            .0
            .iter()
            .take(count)
            .find_map(|entry| {
                if entry[0] != 0 && u32::from(entry[0]) < size {
                    return None;
                }
                let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
                let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
                ico.get(offset..offset.checked_add(len)?)
            })
            .unwrap_or(possu_core::asset!("assets/possu.png"));

        let mut r = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .ok()?;
        let mut pixels = vec![0; r.output_buffer_size()?];
        let info = r.next_frame(&mut pixels).ok()?;
        Icon::from_rgba(pixels, info.width, info.height).ok()
    };
    Some((load(16)?, load(32)?))
}
/// Apply the frame minus the live desktop opening, optionally restoring
/// the portion occupied by the scroll controls.
pub(super) fn clip_window(
    window: &ToolWindow,
    outer: Area,
    inner: Area,
    extra: Option<Area>,
) -> winsafe::SysResult<()> {
    use winsafe::{HRGN, co::RGN};
    let rect = |a: Area| {
        HRGN::CreateRectRgn(winsafe::RECT {
            left: a.l,
            top: a.t,
            right: a.r,
            bottom: a.b,
        })
    };
    let mut frame = rect(outer)?;
    let hole = rect(inner)?;
    frame.CombineRgn(&frame, &hole, RGN::DIFF)?;
    if let Some(bar) = extra {
        let overlay = rect(bar)?;
        frame.CombineRgn(&frame, &overlay, RGN::OR)?;
    }
    native_window(window).SetWindowRgn(&frame, true)?;
    // The OS owns only the successfully installed region. All temporary
    // regions and failed transfers are released by their guards.
    let _ = frame.leak();
    Ok(())
}

/// A temporary opening must close before preview, including on early exit.
pub(super) struct Opening<'a> {
    window: &'a ToolWindow,
    outer: Area,
    inner: Area,
}
impl<'a> Opening<'a> {
    pub(super) fn new(
        window: &'a ToolWindow,
        outer: Area,
        inner: Area,
    ) -> winsafe::SysResult<Self> {
        clip_window(window, outer, inner, None)?;
        Ok(Self {
            window,
            outer,
            inner,
        })
    }
    pub(super) fn expose(&self, bar: Option<Area>) -> bool {
        clip_window(self.window, self.outer, self.inner, bar).is_ok()
    }
}
impl Drop for Opening<'_> {
    fn drop(&mut self) {
        let _ = native_window(self.window).SetWindowRgn(&winsafe::HRGN::NULL, true);
    }
}

/// Wait for the desktop to composite a changed overlay, not every video frame.
pub(super) fn sync_desktop() -> bool {
    winsafe::GdiFlush().is_ok() && winsafe::DwmFlush().is_ok()
}

pub(super) fn create(role: Role, bounds: Area) -> Option<ToolWindow> {
    ToolWindow::create(role, bounds, None, session::configure_loop)
}
fn preview_at(bounds: Area, dpi: u32) -> Option<ToolWindow> {
    ToolWindow::create(
        Role::Preview,
        bounds,
        Some(preview_icons(dpi)?),
        session::configure_loop,
    )
}
pub(super) fn preview() -> Result<(ToolWindow, i32, i32), String> {
    possu_capture::overlay::initialize(session::configure_loop)?;
    let display = ecran::primary().map_err(|err| format!("无法获取主屏工作区，{err}"))?;
    let screen = display.bounds;
    let desktop = Desktop::open().ok_or("无法获取桌面范围。")?;
    let dpi = desktop
        .displays()
        .iter()
        .find(|d| {
            (d.rect.l, d.rect.t, d.rect.r, d.rect.b)
                == (screen.left, screen.top, screen.right, screen.bottom)
        })
        .ok_or("无法获取主屏缩放比例。")?
        .dpi;
    let work = display.work_area;
    let bounds = possu_capture::window::preview_bounds(
        Area {
            l: work.left,
            t: work.top,
            r: work.right,
            b: work.bottom,
        },
        dpi,
    )
    .ok_or("无法获取桌面范围。")?;
    let window = preview_at(bounds, dpi as u32).ok_or("无法创建录屏预览窗口。")?;
    Ok((window, bounds.w(), bounds.h()))
}

#[cfg(test)]
pub(super) unsafe fn snapshot(hwnd: HWND, w: i32, h: i32) -> Surface {
    let shot = Surface::new(w, h).unwrap();
    let dc = GetDC(hwnd);
    assert_ne!(BitBlt(shot.dc(), 0, 0, w, h, dc, 0, 0, SRCCOPY), 0);
    GdiFlush();
    ReleaseDC(hwnd, dc);
    shot
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "isolated desktop, checks process-wide GDI object counts"]
    fn clip_and_pointer_lifetime() {
        let outer = area(0, 0, 320, 180);
        let inner = area(10, 10, 300, 160);
        let bar = area(40, 20, 200, 32);
        let cursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        assert!(!cursor.is_null());
        let process = winsafe::HPROCESS::GetCurrentProcess();
        let objects = || {
            process
                .GetGuiResources(winsafe::co::GR::GDIOBJECTS)
                .unwrap()
        };
        let exercise = |window: &ToolWindow| {
            let hwnd = native_window(window);
            let region = winsafe::HRGN::CreateRectRgn(Default::default()).unwrap();
            {
                let clip = Opening::new(window, outer, inner).unwrap();
                hwnd.GetWindowRgn(&region).unwrap();
                assert!(region.PtInRegion(5, 5));
                assert!(!region.PtInRegion(50, 30));
                assert!(clip.expose(Some(bar)));
                hwnd.GetWindowRgn(&region).unwrap();
                assert!(region.PtInRegion(50, 30));
                assert!(!region.PtInRegion(160, 100));
                assert!(clip.expose(None));
                hwnd.GetWindowRgn(&region).unwrap();
                assert!(!region.PtInRegion(50, 30));
            }
            assert!(hwnd.GetWindowRgnBox().is_err());
            let _pointer = unsafe { cursor::copy(cursor, pt(12, 10)) }.unwrap();
        };
        let window = create(Role::Capture, outer).unwrap();
        exercise(&window);
        let before = objects();
        for _ in 0..128 {
            exercise(&window);
        }
        let after = objects();
        println!("GDI objects after 128 clip and pointer cycles: {before} -> {after}");
        assert_eq!(before, after);
        drop(window);
        for _ in 0..8 {
            let reopened = create(Role::Capture, outer).unwrap();
            exercise(&reopened);
        }
    }

    #[test]
    #[ignore = "requires a Windows desktop"]
    fn primary_display_layout() {
        let (preview, w, h) = preview().unwrap();
        let window = preview.window();
        let desktop = Desktop::open().unwrap();
        for monitor in window.available_monitors() {
            let pos = monitor.position();
            let size = monitor.size();
            let rect = area(pos.x, pos.y, size.width as i32, size.height as i32);
            let dpi = (monitor.scale_factor() * 96.).round() as i32;
            assert!(desktop.displays().contains(&Display { rect, dpi }));
            println!("{rect:?} {dpi} DPI");
        }
        let work = ecran::primary().unwrap().work_area;
        let pos = window.inner_position().unwrap();
        let size = window.inner_size();
        assert_eq!((size.width as i32, size.height as i32), (w, h));
        assert_eq!(pos.x, work.left + (work.right - work.left - w) / 2);
        assert_eq!(pos.y, work.top + (work.bottom - work.top - h) / 2);
        assert!(pos.x >= work.left && pos.y >= work.top);
        assert!(pos.x + w <= work.right && pos.y + h <= work.bottom);
        println!("{work:?} {pos:?} {size:?}");
    }

    #[test]
    fn modal_input_is_scoped_and_dropping_overlay_does_not_quit() {
        unsafe {
            let bounds = area(0, 0, 160, 100);
            assert!(create(Role::Capture, Area::default()).is_none());
            let capture = create(Role::Capture, bounds).unwrap();
            let preview = preview_at(bounds, 96).unwrap();
            let hwnd = preview.raw();
            for kind in [ICON_BIG, ICON_SMALL] {
                assert_ne!(SendMessageW(hwnd, WM_GETICON, kind as usize, 0), 0);
            }
            assert_ne!(PostMessageW(capture.raw(), WM_CLOSE, 0, 0), 0);
            let _timer = preview.timer(11, 10);
            loop {
                let e = preview.event().unwrap();
                if matches!(e, Event::Paint | Event::Move(_) | Event::Release) {
                    continue;
                }
                assert_eq!(e, Event::Timer(11));
                break;
            }
            drop(capture);
            // A slow frame left the timer overdue. Still service new input.
            std::thread::sleep(std::time::Duration::from_millis(15));
            assert_ne!(PostMessageW(hwnd, WM_CLOSE, 0, 0), 0);
            assert_eq!(preview.event(), Some(Event::Close));
            assert_ne!(IsWindow(hwnd), 0);
            drop(preview);
            let reopened = preview_at(bounds, 96).unwrap();
            assert_ne!(IsWindow(reopened.raw()), 0);
        }
    }
}
