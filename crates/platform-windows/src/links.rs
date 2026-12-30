//! Inspect stored destinations without resolving, launching or probing a target.
#![cfg_attr(not(test), forbid(unsafe_code))]
pub use possu_core::shell::Shortcut;
use std::path::{Path, PathBuf};
pub fn target(path: &Path) -> Option<PathBuf> {
    match inspect(path)? {
        Shortcut::Application(target) => target,
        _ => None,
    }
}

pub fn inspect(path: &Path) -> Option<Shortcut> {
    if let Some(link) = possu_core::shell::stored_shortcut(path) {
        return Some(link);
    }
    let link = load(path)?;
    let target = link.target_path?;
    if !target.is_absolute() {
        return None;
    }
    let args: Vec<_> = link.arguments.unwrap_or_default().encode_utf16().collect();
    Some(Shortcut::classify(target, Some(&args)))
}

/// Sizing is independent of launch arguments and never resolves remote links.
pub fn preview_target(path: &Path) -> Option<PathBuf> {
    let _file = crate::metadata::open_local(path)?;
    let target = load(path)?.target_path?;
    (target.is_absolute() && matches!(target.components().next(),
        Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))
    )).then_some(target)
}

fn load(path: &Path) -> Option<lnks::Shortcut> {
    // Keep one apartment per index worker, including consecutive failures.
    thread_local! {
        static SESSION: Option<lnks::com::Session> = lnks::com::Session::new(lnks::com::Type::Mta).ok();
    }
    SESSION.with(|session| session.as_ref().map(|_| ()))?;
    lnks::Shortcut::load(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_actual_windows_shortcut() {
        use windows::{
            Win32::{
                System::Com::*,
                UI::Shell::{IShellLinkW, ShellLink},
            },
            core::{HSTRING, Interface},
        };
        let _com = lnks::com::Session::new(lnks::com::Type::Mta).unwrap();
        let exe = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
        {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("测试.lnk");
            let document = dir.path().join("示例.html");
            std::fs::write(&document, b"test").unwrap();
            unsafe {
                let link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
                let file: IPersistFile = link.cast().unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                let Some(Shortcut::Application(Some(parsed))) =
                    possu_core::shell::stored_shortcut(&path)
                else {
                    panic!("expected a local application")
                };
                assert!(parsed.as_os_str().eq_ignore_ascii_case(exe.as_os_str()));
                assert_eq!(
                    target(&path).unwrap().to_string_lossy().to_lowercase(),
                    exe.to_string_lossy().to_lowercase()
                );
                link.SetArguments(&HSTRING::from("--profile other"))
                    .unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                assert!(target(&path).is_none());
                assert!(
                    preview_target(&path)
                        .unwrap()
                        .as_os_str()
                        .eq_ignore_ascii_case(exe.as_os_str())
                );
                assert_eq!(inspect(&path), Some(Shortcut::Application(None)));
                for (dest, expected, local_fixture) in [
                    (std::env::temp_dir(), Shortcut::Folder, true),
                    (document, Shortcut::File, true),
                    (
                        std::env::current_exe().unwrap().with_extension("html"),
                        Shortcut::File,
                        false,
                    ),
                ] {
                    let other: IShellLinkW =
                        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                    other.SetPath(&HSTRING::from(dest.as_os_str())).unwrap();
                    let file: IPersistFile = other.cast().unwrap();
                    file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                    if local_fixture && !dest.as_os_str().to_string_lossy().starts_with(r"\\") {
                        assert_eq!(
                            preview_target(&path).unwrap().canonicalize().unwrap(),
                            dest.canonicalize().unwrap()
                        );
                        assert_eq!(
                            possu_core::shell::stored_shortcut(&path),
                            Some(expected.clone())
                        );
                    }
                    assert_eq!(inspect(&path), Some(expected));
                    assert_eq!(target(&path), None);
                }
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
