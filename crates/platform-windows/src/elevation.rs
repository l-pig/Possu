use std::{
    ffi::OsStr,
    fs, io,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{
            Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::{MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL},
        },
    },
    w,
};

pub fn ensure_admin() -> bool {
    match check_or_relaunch() {
        Ok(ready) => ready,
        Err(e) => {
            if e.raw_os_error() != Some(ERROR_CANCELLED as i32) {
                let message = wide(OsStr::new(&format!("无法以管理员身份启动 Possu。\n{e}")));
                unsafe { MessageBoxW(null_mut(), message.as_ptr(), w!("Possu"), MB_ICONERROR) };
            }
            false
        }
    }
}

fn is_elevated() -> io::Result<bool> {
    let mut token = null_mut();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut written = 0;
    // Read the process token before any desktop services start.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut written,
        );
        let result = if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(elevation.TokenIsElevated != 0)
        };
        CloseHandle(token);
        result
    }
}

fn parameters(args: &[impl AsRef<OsStr>]) -> io::Result<&'static str> {
    let has = |flag: &str| args.iter().any(|a| a.as_ref() == flag);
    // Never retry a failed elevation or detach a standby process from its pipes.
    if has("--possu-runas") || has("--possu-standby") {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(
        if args
            .first()
            .is_some_and(|a| a.as_ref() == "--possu-capture")
        {
            "--possu-capture --possu-runas"
        } else if has("--background") {
            "--background --possu-runas"
        } else {
            "--possu-runas"
        },
    )
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

fn is_wsl(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    matches!(prefix.kind(), Prefix::UNC(host, _) | Prefix::VerbatimUNC(host, _)
        if host.eq_ignore_ascii_case("wsl.localhost") || host.eq_ignore_ascii_case("wsl$"))
}

// The elevated Windows session may not have access to the WSL share.
// Publish a complete file atomically and reuse it when Possu is already running.
fn stage_local(source: &Path, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let target = dir.join("possu.exe");
    let bytes = fs::read(source)?;
    if fs::read(&target).is_ok_and(|existing| existing == bytes) {
        return Ok(target);
    }
    let temp = dir.join(format!("possu-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = io::Write::write_all(&mut file, &bytes);
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&temp, &target)) {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    Ok(target)
}

fn launch_path() -> io::Result<PathBuf> {
    let source = std::env::current_exe()?;
    if !is_wsl(&source) {
        return Ok(source);
    }
    let local = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
    let dir = PathBuf::from(local).join(r"Possu\wsl-build");
    stage_local(&source, &dir).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "无法更新 {}，请退出正在运行的 Possu 后重试。\n{e}",
                dir.display()
            ),
        )
    })
}

fn check_or_relaunch() -> io::Result<bool> {
    if is_elevated()? {
        return Ok(true);
    }
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let params = wide(OsStr::new(parameters(&args)?));
    let path = launch_path()?;
    let exe = wide(path.as_os_str());
    let directory = wide(
        path.parent()
            .ok_or(io::ErrorKind::InvalidInput)?
            .as_os_str(),
    );
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: exe.as_ptr(),
        lpDirectory: directory.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // The bootstrap process exits immediately after the synchronous Shell call.
    unsafe {
        let hr = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        let result = if ShellExecuteExW(&mut request) == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(false)
        };
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_only_wsl_shares() {
        assert!(is_wsl(Path::new(r"\\wsl.localhost\Ubuntu2604\possu.exe")));
        assert!(is_wsl(Path::new(r"\\?\UNC\WSL$\Ubuntu\possu.exe")));
        assert!(!is_wsl(Path::new(r"C:\Possu\possu.exe")));
        assert!(!is_wsl(Path::new(r"\\server\share\possu.exe")));
    }

    #[test]
    fn stages_and_updates_local_copy() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("possu-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let source = dir.join("source");
        fs::write(&source, b"first")?;
        let target = stage_local(&source, &dir)?;
        assert_eq!(fs::read(&target)?, b"first");
        assert_eq!(stage_local(&source, &dir)?, target);
        fs::write(&source, b"update")?;
        assert_eq!(fs::read(stage_local(&source, &dir)?)?, b"update");
        fs::remove_dir_all(dir)
    }

    #[test]
    fn reads_current_token_without_prompting() {
        is_elevated().unwrap();
    }

    #[test]
    fn forwards_only_startup_modes_and_never_retries() {
        assert_eq!(parameters(&[] as &[&str]).unwrap(), "--possu-runas");
        assert_eq!(
            parameters(&["--background"]).unwrap(),
            "--background --possu-runas"
        );
        assert_eq!(
            parameters(&["--possu-capture"]).unwrap(),
            "--possu-capture --possu-runas"
        );
        assert!(parameters(&["--background", "--possu-runas"]).is_err());
        assert!(parameters(&["--possu-standby"]).is_err());
    }
}
