#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    if std::env::var_os("POSSU_LIVE_FIXTURE").is_some()
        || std::env::args_os().any(|arg| arg == "--snap")
    {
        possu_ui::run_fixture()
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Possu 需要在 Windows 下运行。");
}
