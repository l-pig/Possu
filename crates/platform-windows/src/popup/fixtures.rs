use super::*;
impl Popup {
    pub fn simulate_ctrl_alt(&self, letter: bool) {
        unsafe {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            let vk = if letter { VK_A } else { VK_MENU };
            // Simulate a key on the fixture thread only. Never inject desktop input.
            let mut previous = [0; 256];
            assert_ne!(GetKeyboardState(previous.as_mut_ptr()), 0);
            let mut state = [0u8; 256];
            for vk in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_LMENU, vk] {
                state[vk as usize] = 0x80;
            }
            assert_ne!(SetKeyboardState(state.as_ptr()), 0);
            SendMessageW(
                self.hwnd,
                WM_KEYDOWN,
                vk as usize,
                if vk == VK_A { 0x001e0001 } else { 0x00380001 },
            );
            assert_ne!(SetKeyboardState(previous.as_ptr()), 0);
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
    pub fn test_drag(&self) {
        unsafe {
            let h = self.hwnd;
            assert!(self.visible());
            let mut rect = RECT::default();
            assert_ne!(GetWindowRect(h, &mut rect), 0);
            for cancel in [WM_LBUTTONUP, WM_CANCELMODE, WM_CAPTURECHANGED] {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
                SetCapture(h);
                self.begin_drag();
                let (dx, dy) = DRAG.get().expect("drag anchor");

                for i in 0..80 {
                    let offset = if i % 2 == 0 { -70 } else { 70 };
                    move_popup(
                        h,
                        POINT {
                            x: rect.left + offset + dx,
                            y: rect.top + dy,
                        },
                    );
                }
                SendMessageW(h, cancel, 0, 0);
                assert!(DRAG.get().is_none());
                ReleaseCapture();
                move_popup(h, POINT::default());
                let mut end = RECT::default();
                assert_ne!(GetWindowRect(h, &mut end), 0);
                assert_eq!(end.left, rect.left + 70);
                assert_eq!(end.top, rect.top);
                assert_eq!(IsIconic(h), 0);
            }
        }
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
    pub fn focus_capture_fixture(&mut self) {
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                lpszClassName: CAPTURE_CLASS,
                hInstance: windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(
                    std::ptr::null(),
                ),
                ..Default::default()
            });
        }
        self.focus_auxiliary(CAPTURE_CLASS, CAPTURE_TITLE);
        assert!(is_capture(self.auxiliary));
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
            assert_ne!(GetForegroundWindow(), self.hwnd);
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
