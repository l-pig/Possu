//! Windows services, OS resource ownership and native capture windows.
#![cfg(windows)]
#![cfg_attr(
    not(any(
        feature = "native-index",
        feature = "capture",
        feature = "visual-test",
        test
    )),
    forbid(unsafe_code)
)]
#[cfg(feature = "desktop")]
pub mod clipboard;
#[cfg(feature = "links")]
pub mod links;
pub mod metadata;
#[cfg(feature = "capture")]
mod native;
pub mod paths;
#[cfg(feature = "desktop")]
pub mod shell;
#[cfg(feature = "capture")]
pub use native::{run as run_capture, run_recordings, run_ruler, run_sampler};

#[cfg(feature = "native-extras")]
pub mod icons;
#[cfg(feature = "native-index")]
pub mod mapping;
#[cfg(feature = "native-index")]
pub mod ntfs;

#[cfg(feature = "desktop")]
pub mod standby;

#[cfg(feature = "desktop")]
pub mod pin_shortcut;
#[cfg(feature = "desktop")]
mod pins;
#[cfg(any(feature = "capture", feature = "visual-test"))]
pub mod popup;
#[cfg(feature = "desktop")]
pub use pins::manage_pins;
