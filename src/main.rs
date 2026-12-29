#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
use possu_platform::elevation;

#[cfg(windows)]
fn main() {
    if !elevation::ensure_admin() {
        return;
    }
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some("--possu-recordings") => possu_platform::run_recordings(),
        Some("--possu-capture") => possu_platform::run_capture(),
        Some("--possu-sampler") => possu_platform::run_sampler(),
        Some("--possu-ruler") => possu_platform::run_ruler(),
        _ => possu_ui::run(),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Possu 需要在 Windows 下运行。");
}
