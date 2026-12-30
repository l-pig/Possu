use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

#[derive(Default)]
pub struct Popup {
    hwnd: HWND,
    auxiliary: HWND,
}

unsafe extern "system" fn observe_drag(
    h: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    if simulated_pointer(msg, w) {
        return 0;
    }
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(observe_drag), id);
        }
        DefSubclassProc(h, msg, w, l)
    }
}
use windows_sys::Win32::Foundation::RECT;

// Observe the move request from CPUI without starting a system modal loop
// or touching the desktop pointer. Only armed by the isolated drag fixture.
thread_local! {static DRAG: std::cell::Cell<Option<bool>>=const{std::cell::Cell::new(None)};}
pub(super) fn simulated_pointer(msg: u32, w: usize) -> bool {
    if DRAG.get().is_none() {
        return false;
    }
    // TrackMouseEvent reports the real pointer outside the isolated desktop.
    // It must not cancel the simulated pointer before CPUI receives the press.
    const WM_MOUSELEAVE: u32 = 0x02a3;
    match msg {
        WM_MOUSELEAVE => true,
        WM_NCLBUTTONDOWN if w == HTCAPTION as usize => {
            DRAG.set(Some(true));
            true
        }
        _ => false,
    }
}
impl Popup {
    pub fn attach(&mut self, window: &impl HasWindowHandle) {
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(raw) = handle.as_raw()
        {
            self.hwnd = raw.hwnd.get() as HWND;
        }
    }
    pub fn backdrop(&mut self) {
        unsafe {
            let h = self.hwnd;
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(h, &mut r), 0);
            let class: Vec<_> = "STATIC".encode_utf16().chain([0]).collect();
            let bg = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP | 4,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!bg.is_null());
            SetWindowPos(
                bg,
                h,
                r.left - 60,
                r.top - 60,
                r.right - r.left + 120,
                r.bottom - r.top + 120,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.auxiliary = bg;
        }
    }
    pub fn check_corners(&mut self) {
        unsafe {
            use windows_sys::Win32::Graphics::Gdi::*;
            let mut r = RECT::default();
            GetWindowRect(self.hwnd, &mut r);
            let dc = GetDC(null_mut());
            for (x, y) in [
                (r.left, r.top),
                (r.right - 1, r.top),
                (r.left, r.bottom - 1),
                (r.right - 1, r.bottom - 1),
            ] {
                eprintln!(
                    "corner {:06x} outside {:06x}",
                    GetPixel(dc, x, y),
                    GetPixel(dc, x, r.top - 5)
                );
            }
            ReleaseDC(null_mut(), dc);
        }
        self.close_auxiliary();
    }
    pub fn bounds(&self) -> (i32, i32) {
        let mut r = RECT::default();
        assert_ne!(unsafe { GetWindowRect(self.hwnd, &mut r) }, 0);
        (r.right - r.left, r.bottom - r.top)
    }
    pub fn press_header(&self) {
        assert_ne!(
            unsafe { SetWindowSubclass(self.hwnd, Some(observe_drag), 1, 0) },
            0
        );
        DRAG.set(Some(false));
        unsafe {
            let pos = (24 << 16) | 8;
            SendMessageW(self.hwnd, WM_MOUSEMOVE, 0, pos);
            SendMessageW(self.hwnd, WM_LBUTTONDOWN, 1, pos);
        }
    }
    pub fn move_header(&self) {
        unsafe {
            SendMessageW(self.hwnd, WM_MOUSEMOVE, 1, (24 << 16) | 78);
        }
    }
    pub fn release_header(&self) {
        unsafe {
            PostMessageW(self.hwnd, WM_LBUTTONUP, 0, (24 << 16) | 78);
        }
        assert_eq!(
            DRAG.take(),
            Some(true),
            "CPUI did not initiate a window drag"
        );
    }
    pub fn blur(&mut self) {
        self.focus_auxiliary(windows_sys::w!("STATIC"), std::ptr::null());
    }
    pub fn activate_fixture(&self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};
        unsafe {
            SetActiveWindow(self.hwnd);
            assert_eq!(GetActiveWindow(), self.hwnd);
        }
    }
    fn focus_auxiliary(&mut self, class: *const u16, title: *const u16) {
        unsafe {
            let other = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                title,
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!other.is_null());
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                GetActiveWindow, SetActiveWindow,
            };
            SetActiveWindow(other);
            assert_eq!(GetActiveWindow(), other);

            self.auxiliary = other;
        }
    }
    pub fn close_auxiliary(&mut self) {
        if !self.auxiliary.is_null() {
            unsafe {
                DestroyWindow(self.auxiliary);
            }
            self.auxiliary = null_mut();
        }
    }
}
