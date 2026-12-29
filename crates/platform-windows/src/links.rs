// Only inspect the stored target. Never launch or interactively resolve a link.
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::*,
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};

pub struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub fn init() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        }
        Some(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

use possu_core::shell::default_launch;
pub fn target(path: &Path) -> Option<PathBuf> {
    // The index worker initializes COM and owns all interfaces on this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        let mut buf = vec![0u16; 32768];
        link.GetArguments(&mut buf).ok()?;
        let args = buf[..buf.iter().position(|&c| c == 0)?].to_vec();
        buf[0] = 0;
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let len = buf.iter().position(|&c| c == 0)?;
        let target = PathBuf::from(OsString::from_wide(&buf[..len]));
        (target.is_absolute()
            && target.extension()?.eq_ignore_ascii_case("exe")
            && default_launch(&target, &args))
        .then_some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_actual_windows_shortcut() {
        let _com = Apartment::init().unwrap();
        let exe = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
        {
            let path = std::env::temp_dir().join(format!("possu-{}-测试.lnk", std::process::id()));
            unsafe {
                let link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
                let file: IPersistFile = link.cast().unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                assert_eq!(
                    target(&path).unwrap().to_string_lossy().to_lowercase(),
                    exe.to_string_lossy().to_lowercase()
                );
                link.SetArguments(&HSTRING::from("--profile other"))
                    .unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                assert!(target(&path).is_none());
                let empty: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                let blank: IPersistFile = empty.cast().unwrap();
                blank.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                assert!(target(&path).is_none());
            }
            std::fs::remove_file(path).unwrap();
        }
    }
}
