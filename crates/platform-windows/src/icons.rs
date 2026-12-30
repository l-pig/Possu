//! Only the fallback for images not embedded in a local executable or shortcut.
#![cfg_attr(not(test), forbid(unsafe_code))]
pub use possu_core::shell::{ICON_SIDE as SIDE, IconKey as Key};
use std::path::{Path, PathBuf};

fn pixels(path: &Path) -> Option<Vec<u8>> {
    let icon = file_icon_provider::get_file_icon(path, SIDE as u16).ok()?;
    if (icon.width, icon.height) != (SIDE, SIDE) {
        return None;
    }
    possu_core::shell::straight_icon(icon.pixels)
}
pub fn load(key: &Key) -> Option<Vec<u8>> {
    if let Key::App(path) = key {
        return pixels(path);
    }
    // This provider needs an existing path. Never give it the user's document
    // or directory. Only create an empty file on a cache miss for an extension.
    let dir = tempfile::tempdir().ok()?;
    match key {
        Key::Folder => pixels(dir.path()),
        Key::File(ext) => {
            let mut name = PathBuf::from("file");
            if !ext.is_empty() {
                let text = ext.to_str()?;
                if text.contains(['/', '\\', ':', '\0']) || text.ends_with(['.', ' ']) {
                    return None;
                }
                name.set_extension(ext);
            }
            let path = dir.path().join(name);
            std::fs::File::create_new(&path).ok()?;
            pixels(&path)
        }
        Key::App(_) => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extensions_are_not_paths() {
        for ext in [r"..\folder\item", "../file", "file:stream", "abc.", "abc "] {
            assert!(load(&Key::File(ext.into())).is_none());
        }
    }
    #[test]
    fn shortcut_icon() {
        use windows::{
            Win32::{
                System::Com::*,
                UI::Shell::{IShellLinkW, ShellLink},
            },
            core::{HSTRING, Interface},
        };
        let _com = lnks::com::Session::new(lnks::com::Type::Mta).unwrap();
        let path = std::env::temp_dir().join(format!("possu-icon-{}.lnk", std::process::id()));
        let target = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target.as_os_str())).unwrap();
            let file: IPersistFile = link.cast().unwrap();
            file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
        }
        let icon = load(&Key::App(path.clone()));
        std::fs::remove_file(path).unwrap();
        assert!(icon.is_some());
    }
    #[test]
    fn shell_icons_and_keys() {
        let exe = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("explorer.exe");
        let app = load(&Key::App(exe)).unwrap();
        let folder = load(&Key::Folder).unwrap();
        let doc = load(&Key::File("txt".into())).unwrap();
        assert_ne!(app, folder);
        assert_ne!(folder, doc);
        for pixels in [app, folder, doc] {
            assert_eq!(pixels.len(), (SIDE * SIDE * 4) as usize);
            assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
            assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 128));
        }
    }
}
