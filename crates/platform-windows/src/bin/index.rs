#![windows_subsystem = "windows"]
use known_folders::{KnownFolder, get_known_folder_path};
use possu_platform_windows::ntfs::service::{NAME, descriptor, listen};
use std::{
    env, ffi::OsString, io, os::windows::fs::MetadataExt, sync::mpsc, thread, time::Duration,
};
use windows_service::{
    define_windows_service,
    service::*,
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
define_windows_service!(ffi_main, service_main);

fn service_main(_: Vec<OsString>) {
    let (tx, rx) = mpsc::channel();
    let stop = tx.clone();
    let Ok(handle) = service_control_handler::register(NAME, move |control| {
        match control {
            ServiceControl::Stop => {
                let _ = stop.send(true);
            }
            ServiceControl::Interrogate => {}
            _ => return ServiceControlHandlerResult::NotImplemented,
        }
        ServiceControlHandlerResult::NoError
    }) else {
        return;
    };
    let status = |state, exit| {
        handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: if state == ServiceState::Running {
                ServiceControlAccept::STOP
            } else {
                ServiceControlAccept::empty()
            },
            exit_code: ServiceExitCode::Win32(exit),
            checkpoint: 0,
            wait_hint: Duration::ZERO,
            process_id: None,
        })
    };
    let ok = (|| -> Result<bool> {
        let accept = listen(&env::args().nth(1).ok_or("missing owner")?)?;
        thread::Builder::new().spawn(move || {
            let _ = accept();
            let _ = tx.send(false);
        })?;
        status(ServiceState::Running, 0)?;
        Ok(rx.recv()?)
    })();
    let _ = status(
        ServiceState::Stopped,
        if matches!(ok, Ok(true)) { 0 } else { 1 },
    );
}
fn installer_sid() -> Result<String> {
    let system = get_known_folder_path(KnownFolder::System).ok_or("system path")?;
    let output = std::process::Command::new(system.join("whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .output()?;
    if !output.status.success() {
        return Err("whoami failed".into());
    }
    let sid = String::from_utf8_lossy(&output.stdout)
        .rsplit(',')
        .next()
        .ok_or("owner")?
        .trim()
        .trim_matches('"')
        .to_owned();
    descriptor(&sid)?;
    Ok(sid)
}
fn wait(s: &Service, target: ServiceState) -> Result<()> {
    for _ in 0..100 {
        let state = s.query_status()?.current_state;
        if state == target {
            return Ok(());
        }
        if state == ServiceState::Stopped {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::from(io::ErrorKind::TimedOut).into())
}
enum Operation {
    Install,
    Remove,
    Upgrade,
}
fn manage(op: Operation) -> Result<()> {
    let dir = get_known_folder_path(KnownFolder::ProgramFilesX64)
        .ok_or("Program Files")?
        .join("Possu Index");
    let exe = dir.join("possu-index.exe");
    let upgrade = matches!(op, Operation::Upgrade);
    let expected = if upgrade {
        dir.join("possu-index-next.exe")
    } else {
        exe.clone()
    };
    if env::current_exe()? != expected
        || [dir, exe.clone(), expected.clone()].iter().any(|p| {
            p.symlink_metadata()
                .map_or(true, |m| m.file_attributes() & 0x400 != 0)
        })
    {
        return Err("unexpected service location".into());
    }
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    let rights = ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE;
    if matches!(op, Operation::Install) {
        let info = ServiceInfo {
            name: NAME.into(),
            display_name: "Possu NTFS Index".into(),
            service_type: ServiceType::OWN_PROCESS,
            start_type: ServiceStartType::AutoStart,
            error_control: ServiceErrorControl::Normal,
            executable_path: exe,
            launch_arguments: vec![installer_sid()?.into()],
            dependencies: vec![],
            account_name: None,
            account_password: None,
        };
        let s = manager.create_service(&info, rights | ServiceAccess::START)?;
        if let Err(e) = s
            .start::<&str>(&[])
            .map_err(Into::into)
            .and_then(|_| wait(&s, ServiceState::Running))
        {
            let _ = s.stop();
            s.delete()?;
            return Err(e);
        }
    } else {
        let s = manager.open_service(
            NAME,
            rights | ServiceAccess::QUERY_CONFIG | ServiceAccess::START,
        )?;
        let cfg = s.query_config()?;
        let command = cfg.executable_path.to_str().ok_or("command")?;
        let owner = command
            .strip_prefix(&format!("\"{}\" ", exe.display()))
            .ok_or("foreign service")?;
        descriptor(owner)?;
        let running = s.query_status()?.current_state != ServiceState::Stopped;
        if running {
            s.stop()?;
            wait(&s, ServiceState::Stopped)?;
        }
        if upgrade {
            // Keep the service registration and its authorized account unchanged.
            let backup = exe.with_extension("previous");
            let resume = || -> Result<()> {
                if running {
                    s.start::<&str>(&[])?;
                    wait(&s, ServiceState::Running)?;
                }
                Ok(())
            };
            let replace = || -> Result<()> {
                let mut output = tempfile::NamedTempFile::new_in(exe.parent().unwrap())?;
                io::copy(&mut std::fs::File::open(&expected)?, &mut output)?;
                output.as_file().sync_all()?;
                let staged = output.into_temp_path();
                std::fs::hard_link(&exe, &backup)?;
                for _ in 0..30 {
                    if std::fs::rename(&staged, &exe).is_ok() {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                std::fs::remove_file(&backup)?;
                Err("service executable busy".into())
            };
            if let Err(e) = replace() {
                resume()?;
                return Err(e);
            }
            if let Err(e) = resume() {
                let _ = s.stop();
                wait(&s, ServiceState::Stopped)?;
                std::fs::rename(&backup, &exe)?;
                resume()?;
                return Err(e);
            }
            std::fs::remove_file(backup)?;
        } else {
            s.delete()?;
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("--install") => manage(Operation::Install),
        Some("--remove") => manage(Operation::Remove),
        Some("--upgrade") => manage(Operation::Upgrade),
        _ => Ok(service_dispatcher::start(NAME, ffi_main)?),
    }
}
#[test]
fn installer_has_account_sid() {
    installer_sid().unwrap();
}

#[test]
fn client_permissions() {
    use interprocess::os::windows::named_pipe::{PipeListenerOptions, pipe_mode};
    use std::os::windows::fs::OpenOptionsExt;
    for (suffix, sid, access, allowed) in [
        ("Owner", installer_sid().unwrap(), 0x100083, true),
        ("Other", "S-1-5-21-1-2-3-1001".to_owned(), 0x100083, false),
    ] {
        let name = format!(r"\\.\pipe\Possu.Acl.{}.{suffix}", std::process::id());
        let server = PipeListenerOptions::new()
            .path(name.as_str())
            .accept_remote(false)
            .security_descriptor(Some(descriptor(&sid).unwrap()))
            .create_duplex::<pipe_mode::Bytes>()
            .unwrap();
        let result = std::fs::OpenOptions::new()
            .access_mode(access)
            .security_qos_flags(0)
            .open(&name);
        assert_eq!(result.is_ok(), allowed, "{suffix}");
        if allowed {
            let _client = result.unwrap();
            // accept creates a second server instance under the test user token.
            assert_eq!(
                server.accept().unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        } else {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
    }
}
