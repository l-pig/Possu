//! CPUI owns the window. This adapter never creates a second event loop.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ptr::null_mut, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

pub(crate) const CAPTURE_CLASS: *const u16 = windows_sys::w!("PossuCapture");
pub(crate) const CAPTURE_TITLE: *const u16 = windows_sys::w!("Possu Capture");

// The editor is a separate process. Its window is renamed when converted to a pin.
pub fn capture_focused() -> bool {
    is_capture(unsafe { GetForegroundWindow() })
}
fn is_capture(hwnd: HWND) -> bool {
    !hwnd.is_null() && hwnd == unsafe { FindWindowW(CAPTURE_CLASS, CAPTURE_TITLE) }
}

pub enum Notification {
    Blur,
    Recompose,
    Record(usize, RecordingInput),
}
pub enum Key {
    Text(String),
    Function(u8),
    Enter,
    Tab,
}
pub struct KeyEvent {
    pub key: Key,
    pub shift: bool,
    pub logo: bool,
}
type Listener = Rc<dyn Fn(Notification)>;
// One launcher per UI thread. Clone before dispatch so reentrant destruction is safe.
thread_local! {static LISTENER: std::cell::RefCell<Option<Listener>>=const { std::cell::RefCell::new(None) };}
fn notify(event: Notification) {
    let listener = LISTENER.with_borrow(Clone::clone);
    if let Some(send) = listener {
        send(event)
    }
}
#[derive(Default)]
pub struct Popup {
    hwnd: HWND,
    #[cfg(feature = "visual-test")]
    auxiliary: HWND,
}
pub struct Bounds {
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    left: i32,
    top: i32,
}
impl Popup {
    pub fn attached(&self) -> bool {
        !self.hwnd.is_null()
    }
    pub fn attach(
        &mut self,
        window: &impl HasWindowHandle,
        send: impl Fn(Notification) + 'static,
    ) -> bool {
        if self.attached() || LISTENER.with_borrow(Option::is_some) {
            return false;
        }
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return false;
        };
        let h = raw.hwnd.get() as HWND;
        if unsafe {
            GetWindowThreadProcessId(h, null_mut())
                != windows_sys::Win32::System::Threading::GetCurrentThreadId()
        } {
            return false;
        }
        self.hwnd = h;
        configure_popup(h, Rc::new(send))
    }
    pub fn round_corners(&self) -> bool {
        use windows_sys::Win32::Graphics::Dwm::*;
        let preference = DWMWCP_ROUND;
        unsafe {
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                std::ptr::from_ref(&preference).cast(),
                size_of_val(&preference) as u32,
            ) >= 0
        }
    }
    pub fn visible(&self) -> bool {
        self.attached() && unsafe { IsWindowVisible(self.hwnd) != 0 }
    }
    pub fn focused(&self) -> bool {
        self.attached() && unsafe { GetForegroundWindow() == self.hwnd }
    }
    pub fn choose(&self, folder: bool) -> crate::Result<Option<std::path::PathBuf>> {
        crate::shell::choose(self.hwnd, folder)
    }
    pub fn recording(&self, index: Option<usize>) {
        if self.attached() {
            RECORDING.set(index);
        }
    }
    pub fn end_drag(&self) {
        DRAG.set(None)
    }
    pub fn bounds(&self) -> Option<Bounds> {
        let mut r = RECT::default();
        unsafe {
            if !self.attached() || GetWindowRect(self.hwnd, &mut r) == 0 {
                return None;
            }
            let scale = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd) as f32 / 96.;
            Some(Bounds {
                width: r.right - r.left,
                height: r.bottom - r.top,
                left: r.left,
                top: r.top,
                scale,
            })
        }
    }
    pub fn place(&self, old: &Bounds, width: i32, height: i32, target_height: i32) {
        use windows_sys::Win32::Graphics::Gdi::*;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut top = old.top;
        unsafe {
            if GetMonitorInfoW(
                MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) != 0
            {
                top = top
                    .min(info.rcWork.bottom - target_height)
                    .max(info.rcWork.top);
            }
            SetWindowPos(
                self.hwnd,
                null_mut(),
                old.left + (old.width - width) / 2,
                top,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    pub fn set_height(&self, h: i32) {
        unsafe {
            let hwnd = self.hwnd;
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect) != 0 && rect.bottom - rect.top != h {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    0,
                    0,
                    rect.right - rect.left,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}
pub fn enter_down() -> bool {
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(13) < 0 }
}
// winit implements decorations(false) through WM_NCCALCSIZE. It still
// writes caption styles on visibility changes, letting Windows paint a
// classic frame over the layered client area when activation changes.
fn popup_style(style: u32) -> u32 {
    (style & !(WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME))
        | WS_POPUP
}

// winit already owns mouse capture during a left-button press. Move the
// popup directly, without entering the shell's caption drag / shake loop.
thread_local! {
    static RECORDING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static DRAG: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

impl Popup {
    pub fn begin_drag(&self) {
        let h = self.hwnd;
        let mut pt = POINT::default();
        let mut r = RECT::default();
        unsafe {
            if DRAG.get().is_none()
                && !h.is_null()
                && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == h
                && GetCursorPos(&mut pt) != 0
                && GetWindowRect(h, &mut r) != 0
            {
                DRAG.set(Some((pt.x - r.left, pt.y - r.top)));
            }
        }
    }
}

fn move_popup(h: HWND, pt: POINT) {
    if let Some((dx, dy)) = DRAG.get() {
        unsafe {
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r) != 0 && (r.left, r.top) == (pt.x - dx, pt.y - dy) {
                return;
            }
            SetWindowPos(
                h,
                null_mut(),
                pt.x - dx,
                pt.y - dy,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

pub enum RecordingInput {
    CtrlAlt,
    Chord(KeyEvent),
}

// Ctrl+Alt can yield no logical character. Use the virtual key and the
// modifier state of this message while the shortcut recorder owns input.
fn ctrl_alt_key(vk: u16) -> Option<RecordingInput> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let down = |key: u16| unsafe { GetKeyState(key.into()) < 0 };
    if !down(VK_CONTROL) || !down(VK_MENU) {
        return None;
    }
    let key = match vk {
        VK_MENU | VK_CONTROL => return Some(RecordingInput::CtrlAlt),
        VK_A..=VK_Z | VK_0..=VK_9 => Key::Text(char::from(vk as u8).to_string()),
        VK_F1..=VK_F12 => Key::Function((vk - VK_F1 + 1) as u8),
        VK_OEM_3 => Key::Text("`".into()),
        VK_SPACE => Key::Text(" ".into()),
        VK_RETURN => Key::Enter,
        VK_TAB => Key::Tab,
        _ => return None,
    };
    Some(RecordingInput::Chord(KeyEvent {
        key,
        shift: down(VK_SHIFT),
        logo: down(VK_LWIN) || down(VK_RWIN),
    }))
}

unsafe extern "system" fn popup_proc(
    h: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _data: usize,
) -> isize {
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(index) = RECORDING.get()
                && let Some(event) = ctrl_alt_key(w as u16)
            {
                let consume = matches!(event, RecordingInput::Chord(_));
                if l & (1 << 30) == 0 {
                    notify(Notification::Record(index, event));
                }
                if consume {
                    return 0;
                }
            }
        }
        WM_SYSCOMMAND if w & 0xfff0 == SC_MAXIMIZE as usize => return 0,
        WM_STYLECHANGING if l != 0 => {
            // Windows supplies a writable STYLESTRUCT for this message.
            let styles = unsafe { &mut *(l as *mut STYLESTRUCT) };
            match w as i32 {
                GWL_STYLE => styles.styleNew = popup_style(styles.styleNew),
                GWL_EXSTYLE => styles.styleNew &= !WS_EX_WINDOWEDGE,
                _ => {}
            }
        }
        // Pass activation through to winit, but tell DefWindowProc to
        // skip its non-client repaint, including during deactivation.
        WM_NCACTIVATE => return unsafe { DefSubclassProc(h, msg, w, -1) },
        WM_MOUSEMOVE if DRAG.get().is_some() => {
            let mut pt = POINT::default();
            if w & 1 == 0 || unsafe { GetForegroundWindow() != h } {
                DRAG.set(None);
            } else if unsafe { GetCursorPos(&mut pt) != 0 } {
                move_popup(h, pt);
                return 0;
            }
        }
        WM_LBUTTONUP | WM_CANCELMODE | WM_CAPTURECHANGED => DRAG.set(None),
        WM_SETTINGCHANGE => notify(Notification::Recompose),
        WM_ACTIVATE => {
            if w as u16 == WA_INACTIVE as u16 {
                DRAG.set(None);
                // The foreground window may still be changing during WM_ACTIVATE.
                if is_capture(l as HWND) {
                    return unsafe { DefSubclassProc(h, msg, w, l) };
                }
            }
            // Don't hide reentrantly inside a Windows focus notification.
            notify(if w as u16 == WA_INACTIVE as u16 {
                Notification::Blur
            } else {
                Notification::Recompose
            });
        }
        WM_NCDESTROY => unsafe {
            RECORDING.set(None);
            DRAG.set(None);
            RemoveWindowSubclass(h, Some(popup_proc), id);
            LISTENER.set(None);
        },
        _ => {}
    }
    unsafe { DefSubclassProc(h, msg, w, l) }
}

fn configure_popup(h: HWND, listener: Listener) -> bool {
    unsafe {
        if SetWindowSubclass(h, Some(popup_proc), 1, 0) == 0 {
            return false;
        }
        LISTENER.set(Some(listener));
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(h, GWL_STYLE, popup_style(style) as i32);
        SetWindowLongW(h, GWL_EXSTYLE, (ex & !WS_EX_WINDOWEDGE) as i32);
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
    true
}

impl Popup {
    pub fn sync_region(&self, radius: f32, previous: &mut Option<(i32, i32, i32)>, _verify: bool) {
        let h = self.hwnd;
        use windows_sys::Win32::{Graphics::Gdi::*, UI::HiDpi::GetDpiForWindow};
        unsafe {
            let mut bounds = RECT::default();
            if GetWindowRect(h, &mut bounds) == 0 {
                return;
            }
            let (w, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
            let diameter = (radius * GetDpiForWindow(h) as f32 / 48.).round() as i32;
            let key = (w, height, diameter);
            if w <= 0 || height <= 0 || diameter <= 0 || *previous == Some(key) {
                return;
            }
            // GDI excludes the bottom and right edges of the rounded rectangle.
            let region = CreateRoundRectRgn(0, 0, w + 1, height + 1, diameter, diameter);
            if region.is_null() {
                return;
            }
            if SetWindowRgn(h, region, 1) == 0 {
                DeleteObject(region);
                return;
            }
            // Ownership now belongs to Windows.
            *previous = Some(key);
            #[cfg(feature = "visual-test")]
            if _verify {
                let check = CreateRectRgn(0, 0, 0, 0);
                assert_ne!(GetWindowRgn(h, check), 0);
                for x in [0, w - 1] {
                    for y in [0, height - 1] {
                        assert_eq!(PtInRegion(check, x, y), 0);
                    }
                    assert_ne!(PtInRegion(check, x, height / 2), 0);
                }
                DeleteObject(check);
            }
        }
    }
}
pub fn animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut enabled).cast(),
            0,
        );
    }
    enabled != 0
}
#[cfg(feature = "visual-test")]
mod fixtures;
pub fn logo_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetKeyState(VK_LWIN as i32) < 0 || GetKeyState(VK_RWIN as i32) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_cannot_return_on_visibility_change() {
        for visible in [0, WS_VISIBLE] {
            let keep = WS_CLIPSIBLINGS | WS_CLIPCHILDREN | visible;
            let flags = popup_style(keep | WS_OVERLAPPEDWINDOW);
            assert_eq!(flags, keep | WS_POPUP);
            assert_eq!(popup_style(flags), flags);
        }
    }
}
