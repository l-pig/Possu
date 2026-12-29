//! Pins run in separate capture processes. Discover live windows at menu time.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::popup::CAPTURE_CLASS;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::*, UI::WindowsAndMessaging::*};

pub(crate) const RESTORE: u32 = WM_APP + 71;
#[cfg(feature = "capture")]
pub(crate) const ENABLE: u32 = WM_APP + 72;

pub(crate) unsafe fn windows() -> Vec<HWND> {
    let mut result = Vec::new();
    let mut after = null_mut();
    loop {
        after = FindWindowExW(
            null_mut(),
            after,
            CAPTURE_CLASS,
            windows_sys::w!("Possu Pin"),
        );
        if after.is_null() || result.contains(&after) {
            break;
        }
        result.push(after);
    }
    result
}

pub(crate) unsafe fn active(hwnd: HWND) -> bool {
    GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT as isize != 0
}

pub(crate) unsafe fn restore(pins: &[HWND]) {
    for &hwnd in pins {
        if active(hwnd) {
            PostMessageW(hwnd, RESTORE, 0, 0);
        }
    }
}

/// Use an independent popup owner so this also works during lightweight standby.
pub fn manage_pins() {
    unsafe {
        let pins = windows();
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            windows_sys::w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if owner.is_null() {
            return;
        }
        let menu = CreatePopupMenu();
        if !menu.is_null() {
            for (i, &hwnd) in pins.iter().enumerate() {
                let w = GetPropW(hwnd, windows_sys::w!("Possu.Pin.Width")) as usize;
                let h = GetPropW(hwnd, windows_sys::w!("Possu.Pin.Height")) as usize;
                let on = active(hwnd);
                let state = if on { " [穿透中]  取消穿透" } else { "" };
                let title: Vec<_> = format!("贴图 #{} · {w}×{h}{state}", i + 1)
                    .encode_utf16()
                    .chain([0])
                    .collect();
                AppendMenuW(
                    menu,
                    if on { MF_STRING } else { MF_GRAYED },
                    i + 2,
                    title.as_ptr(),
                );
            }
            if !pins.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            let any = pins.iter().any(|&p| active(p));
            AppendMenuW(
                menu,
                if any { MF_STRING } else { MF_GRAYED },
                1,
                windows_sys::w!("一键恢复全部"),
            );
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            SetForegroundWindow(owner);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                owner,
                null(),
            ) as usize;
            DestroyMenu(menu);
            if id == 1 {
                restore(&pins)
            } else if id >= 2
                && let Some(pin) = pins.get(id - 2)
            {
                restore(std::slice::from_ref(pin))
            }
        }
        DestroyWindow(owner);
    }
}
