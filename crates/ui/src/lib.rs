#![cfg(windows)]
#![forbid(unsafe_code)]
mod executable_icon;
use possu_core::commands;
mod desktop;
#[cfg(feature = "screen-tools")]
pub use desktop::{install_error, run_dialog};
pub use desktop::{run, stop_for_update};
#[cfg(feature = "visual-test")]
static FIXTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "visual-test")]
pub fn run_fixture() {
    FIXTURE.store(true, std::sync::atomic::Ordering::Relaxed);
    desktop::run()
}
fn visual() -> bool {
    #[cfg(feature = "visual-test")]
    {
        FIXTURE.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(feature = "visual-test"))]
    {
        false
    }
}
