#![forbid(unsafe_code)]
#[cfg(any(windows, test))]
mod commands;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
pub use desktop::run;
#[cfg(all(windows, feature = "visual-test"))]
static FIXTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(all(windows, feature = "visual-test"))]
pub fn run_fixture() {
    FIXTURE.store(true, std::sync::atomic::Ordering::Relaxed);
    desktop::run()
}
#[cfg(windows)]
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
