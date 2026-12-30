#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() {
    #[cfg(feature = "distribution")]
    possu_core::resources::set_mapper(possu_platform::mapping::map_asset);
    #[cfg(feature = "distribution")]
    possu_core::resources::initialize().expect("installed assets");
    #[cfg(feature = "screen-core")]
    if std::env::args_os().any(|a| a == "--possu-dialog") {
        possu_ui::run_dialog().unwrap();
        return;
    }
    if std::env::var_os("POSSU_LIVE_FIXTURE").is_some()
        || std::env::args_os().any(|arg| arg == "--snap")
    {
        possu_ui::run_fixture()
    }
}
