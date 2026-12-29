//! Windows services, OS resource ownership and native capture windows.
#![cfg(windows)]
pub mod clipboard;
pub mod elevation;
pub mod instance;
pub mod links;
#[cfg(feature = "capture")]
mod native;
pub mod process;
pub mod shell;
#[cfg(feature = "capture")]
pub use native::{run as run_capture, run_recordings, run_ruler, run_sampler};
pub mod hotkey;
pub mod icons;
pub mod mapping;
pub mod ntfs;

pub mod login;
pub mod standby;
pub use windows::core::Result;

/// RAII guard for the caller's single-threaded WinRT apartment.
pub struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub fn init() -> Result<Self> {
        use windows::Win32::System::WinRT::*;
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // The guard cannot be sent to another thread and was initialized successfully.
        unsafe {
            windows::Win32::System::WinRT::RoUninitialize();
        }
    }
}
pub mod pin_shortcut;
mod pins;
pub mod popup;
pub use pins::manage_pins;
