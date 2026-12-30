#![forbid(unsafe_code)]
#![cfg_attr(feature = "desktop-core", windows_subsystem = "windows")]

#[cfg(feature = "desktop-core")]
fn main() {
    use possu_core::commands::Command;
    #[cfg(feature = "distribution")]
    let _running = distribution_guard();
    #[cfg(feature = "distribution")]
    installation();
    #[cfg(feature = "screen-core")]
    if std::env::args_os().nth(1).as_deref() == Some(possu_platform::popup::FLAG.as_ref()) {
        if let Err(err) = possu_ui::run_dialog() {
            eprintln!("Possu: {err}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(feature = "native-index")]
    {
        use possu_platform::ntfs::helper;
        if std::env::var_os("POSSU_INDEX").as_deref() == Some("helper".as_ref()) {
            helper::enable()
        }
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(helper::FLAG.as_ref()) {
            let Some(path) = args.next() else {
                std::process::exit(2)
            };
            if args.next().is_some() || helper::serve(std::path::Path::new(&path)).is_err() {
                std::process::exit(1)
            }
            return;
        }
    }
    if let Some(command) = std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(Command::from_argument)
    {
        if let Some(tool) = possu_platform::screens::resolve(command) {
            tool.run()
        }
        return;
    }
    possu_ui::run()
}

#[cfg(not(feature = "desktop-core"))]
mod cli;
#[cfg(not(feature = "desktop-core"))]
fn main() -> std::process::ExitCode {
    cli::run()
}

#[cfg(feature = "distribution")]
fn installation() {
    use possu_core::resources;
    resources::set_mapper(possu_platform::mapping::map_asset);
    let arg = std::env::args_os().nth(1);
    let check = arg.as_deref() == Some("--check-install".as_ref());
    let migrate = arg.as_deref() == Some("--migrate-data".as_ref());
    if arg.as_deref() == Some(possu_platform::ntfs::helper::FLAG.as_ref()) {
        return;
    }
    let init = match arg.as_deref().and_then(|arg| arg.to_str()) {
        Some("--background" | "--possu-standby") => resources::initialize_tray(),
        _ => resources::initialize(),
    };
    if let Err(path) = init {
        if !check && !migrate {
            possu_ui::install_error(format!("安装文件缺失或损坏，请重新安装 Possu。\n{path}"));
        }
        std::process::exit(3);
    }
    if check {
        std::process::exit(0);
    }
    if migrate {
        std::process::exit(match possu_platform::migration::import_legacy() {
            Ok(()) => 0,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => 4,
            Err(_) => 5,
        });
    }
    if possu_platform::migration::check_writable().is_err() {
        possu_ui::install_error("无法写入 UserData。请检查安装目录的写入权限。".into());
        std::process::exit(6);
    }
}

#[cfg(feature = "distribution")]
fn distribution_guard() -> Option<std::fs::File> {
    let root = possu_core::resources::root()?;
    let flag = std::env::args_os().nth(1);
    match flag.as_ref().and_then(|s| s.to_str()) {
        Some("--check-install") => return None,
        Some("--prepare-update") => {
            std::process::exit(if possu_ui::stop_for_update() { 10 } else { 0 })
        }
        Some("--update") => std::process::exit(
            if std::process::Command::new(root.join("PossuUpdate.exe"))
                .spawn()
                .is_ok()
            {
                0
            } else {
                1
            },
        ),
        _ => {}
    }
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".running.lock"))
        .unwrap_or_else(|_| std::process::exit(6));
    if flag.as_deref() == Some("--resume-update".as_ref()) {
        if file.lock_shared().is_err() {
            std::process::exit(7)
        }
    } else if file.try_lock_shared().is_err() {
        std::process::exit(7)
    }
    if root.join(".possu-update/pending").exists() {
        possu_ui::install_error("更新中断，请运行安装目录中的 PossuUpdate.exe 恢复。".into());
        std::process::exit(8);
    }
    Some(file)
}
