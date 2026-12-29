//! One launcher per Windows logon session. The event also queues a wake-up
//! when a second invocation arrives before the first window is ready.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
};

pub struct WakeEvent(pub(crate) OwnedHandle);
pub enum Instance {
    Primary(WakeEvent),
    Existing,
}

fn acquire(name: &str, notify: bool) -> std::io::Result<Instance> {
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // Auto-reset lets the waiter consume one notification at a time.
    let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if raw.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // CreateEventW returns a new owned handle even when the event existed.
    let event = unsafe { OwnedHandle::from_raw_handle(raw) };
    if existing {
        if notify && unsafe { SetEvent(event.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Instance::Existing)
    } else {
        Ok(Instance::Primary(WakeEvent(event)))
    }
}

const NAME: &str = r"Local\Possu.Launcher.Wake.8b51d49c";
pub fn join() -> std::io::Result<WakeEvent> {
    use windows_sys::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
    let name: Vec<_> = NAME.encode_utf16().chain([0]).collect();
    let raw = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if raw.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(WakeEvent(unsafe { OwnedHandle::from_raw_handle(raw) }))
}

pub fn start() -> std::io::Result<Instance> {
    acquire(NAME, !std::env::args_os().any(|arg| arg == "--background"))
}

pub fn wait(event: &WakeEvent) -> bool {
    // SAFETY: event is borrowed for the entire wait.
    unsafe { WaitForSingleObject(event.0.as_raw_handle(), INFINITE) == WAIT_OBJECT_0 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_launch_signals_only_the_first_process() {
        let name = format!(r"Local\Possu.Test.{}", std::process::id());
        let Instance::Primary(event) = acquire(&name, true).unwrap() else {
            panic!()
        };
        assert!(matches!(acquire(&name, false), Ok(Instance::Existing)));
        let signaled =
            || unsafe { WaitForSingleObject(event.0.as_raw_handle(), 0) } == WAIT_OBJECT_0;
        assert!(!signaled());
        for _ in 0..2 {
            assert!(matches!(acquire(&name, true), Ok(Instance::Existing)));
            assert!(signaled());
            assert!(!signaled());
        }
        drop(event);
        assert!(matches!(acquire(&name, true), Ok(Instance::Primary(_))));
    }
}
