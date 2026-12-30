#![cfg(windows)]
//! Safe Rust access to shared logic and platform services.
#![forbid(unsafe_code)]
pub use possu_core::time;
#[cfg(feature = "desktop-core")]
pub mod handoff;
#[cfg(feature = "desktop-core")]
pub mod hotkey;
#[cfg(feature = "desktop-core")]
pub mod migration;
pub mod paths;
#[cfg(feature = "desktop-core")]
pub mod screens;
pub mod process {
    #[cfg(feature = "desktop-core")]
    pub use crate::services::stats::counters;
    pub use possu_core::process::*;
}
#[cfg(feature = "desktop-core")]
pub mod clipboard;
#[cfg(feature = "native-extras")]
pub use possu_platform_windows::icons;
#[cfg(feature = "links")]
pub use possu_platform_windows::links;
#[cfg(any(feature = "visual-test", feature = "capture"))]
pub use possu_platform_windows::popup;
#[cfg(feature = "desktop")]
pub use possu_platform_windows::{manage_pins, pin_shortcut, standby};
#[cfg(feature = "native-index")]
pub use possu_platform_windows::{mapping, ntfs};
#[cfg(feature = "capture")]
pub use possu_platform_windows::{run_capture, run_recordings, run_ruler, run_sampler};

pub mod metadata {
    pub use possu_platform_windows::metadata::*;
    use std::fs::Metadata;

    // Keep the existing index timestamp units across all backends.
    pub fn modified(meta: &Metadata) -> u64 {
        let Ok(time) = meta.modified() else { return 0 };
        let ticks = match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => (d.as_nanos() / 100) as i128,
            Err(e) => -((e.duration().as_nanos() / 100) as i128),
        };
        (ticks + 116_444_736_000_000_000).try_into().unwrap_or(0)
    }

    #[cfg(test)]
    #[test]
    fn index_time_keeps_100ns_ticks() {
        use std::time::{Duration, UNIX_EPOCH};
        let dir = std::env::temp_dir();
        let meta = dir.metadata().unwrap();
        let ticks = modified(&meta);
        let time = meta.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
        assert_eq!(
            Duration::from_nanos((ticks - 116_444_736_000_000_000) * 100).as_nanos(),
            time.as_nanos() / 100 * 100
        );
    }
}

#[cfg(feature = "desktop-core")]
pub mod login;
#[cfg(feature = "desktop-core")]
mod services;
#[cfg(feature = "desktop-core")]
pub use services::shell;
