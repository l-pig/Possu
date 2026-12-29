//! Safe Rust access to shared logic and platform services.
#![forbid(unsafe_code)]
pub use possu_core::time;
pub mod process {
    pub use possu_core::process::*;
    #[cfg(windows)]
    pub use possu_platform_windows::process::{counters, memory, trim_working_set};
}
#[cfg(windows)]
pub use possu_platform_windows::clipboard;
#[cfg(windows)]
pub use possu_platform_windows::{Apartment, Result, login, standby};
#[cfg(windows)]
pub use possu_platform_windows::{elevation, instance, links, shell};
#[cfg(windows)]
pub use possu_platform_windows::{hotkey, icons, mapping, ntfs};
#[cfg(all(windows, feature = "capture"))]
pub use possu_platform_windows::{run_capture, run_recordings, run_ruler, run_sampler};

#[cfg(windows)]
pub use possu_platform_windows::{manage_pins, pin_shortcut, popup};
