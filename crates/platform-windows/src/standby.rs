//! Wait for either the instance event or the tray and hotkey mailboxes.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0, System::Threading::*, UI::WindowsAndMessaging::*,
};
const ACTION: u32 = WM_APP + 155;
pub enum Signal {
    Instance,
    Quit,
    Action,
}
pub fn waker() -> impl Fn() + Send + Sync + 'static {
    // PostThreadMessage requires a queue to exist before the first post.
    let tid = unsafe { GetCurrentThreadId() };
    unsafe {
        PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
    }
    move || unsafe {
        PostThreadMessageW(tid, ACTION, 0, 0);
    }
}
pub fn next(event: &crate::instance::WakeEvent) -> Signal {
    let raw = event.0.as_raw_handle();
    let mut msg = MSG::default();
    loop {
        // SAFETY: event outlives the wait. Only pump messages on the calling thread.
        unsafe {
            if MsgWaitForMultipleObjectsEx(1, &raw, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                != WAIT_OBJECT_0 + 1
            {
                return Signal::Instance;
            }
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Signal::Quit;
                }
                if msg.message == ACTION && msg.hwnd.is_null() {
                    return Signal::Action;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
// Preserve lone surrogates across standby handoff without exposing native string types.
pub fn encode_path(path: &std::path::Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn decode_path(bytes: &[u8]) -> io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let (words, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let units: Vec<_> = words.iter().copied().map(u16::from_le_bytes).collect();
    Ok(std::ffi::OsString::from_wide(&units).into())
}

pub fn parent(pid: u32) -> io::Result<OwnedHandle> {
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let parent = unsafe { OwnedHandle::from_raw_handle(raw) };
    Ok(parent)
}
pub fn exited(parent: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(parent.as_raw_handle(), 15000) == WAIT_OBJECT_0 }
}
