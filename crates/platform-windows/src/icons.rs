use std::{ffi::OsString, os::windows::ffi::OsStrExt, path::PathBuf, ptr::null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub const SIDE: u32 = 32;
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    App(PathBuf),
    File(OsString),
    Folder,
}
pub fn load(key: &Key) -> Option<Vec<u8>> {
    // Only actual programs and shortcuts need a path lookup. Asking by
    // attributes avoids opening user documents or traversing folders.
    let (path, attrs, extra) = match key {
        Key::Folder => (
            OsString::from("folder"),
            FILE_ATTRIBUTE_DIRECTORY,
            SHGFI_USEFILEATTRIBUTES,
        ),
        Key::File(ext) => {
            let mut name = OsString::from("file");
            if !ext.is_empty() {
                name.push(".");
                name.push(ext);
            }
            (name, FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES)
        }
        Key::App(path) => (path.as_os_str().to_owned(), 0, 0),
    };
    let wide: Vec<_> = path.encode_wide().chain([0]).collect();
    let mut info = SHFILEINFOW::default();
    // SAFETY: the path is terminated and info is writable for the declared size.
    let ok = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            attrs,
            &mut info,
            std::mem::size_of_val(&info) as u32,
            SHGFI_ICON | SHGFI_LARGEICON | extra,
        )
    };
    if ok == 0 || info.hIcon.is_null() {
        return None;
    }
    let rgba = raster(info.hIcon);
    // SHGFI_ICON transfers ownership to us.
    unsafe {
        DestroyIcon(info.hIcon);
    }
    rgba
}

fn raster(icon: HICON) -> Option<Vec<u8>> {
    let side = SIDE as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // Draw on both black and white to recover straight alpha for both old
    // mask-based icons and modern 32-bit icons. Each DIB scanline is aligned.
    let mut bits = null_mut();
    // SAFETY: the DC and top-down DIB are worker-local. Flush GDI before
    // reading the buffer, then unselect the bitmap before releasing handles.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let result = if old.is_null() || bits.is_null() {
            None
        } else {
            let len = (SIDE * SIDE * 4) as usize;
            let ptr = bits.cast::<u8>();
            let draw = |bg: u8| {
                ptr.write_bytes(bg, len);
                DrawIconEx(dc, 0, 0, icon, side, side, 0, null_mut(), DI_NORMAL) != 0
                    && GdiFlush() != 0
            };
            if draw(0) {
                let rgba = std::slice::from_raw_parts(ptr, len).to_vec();
                if draw(255) {
                    let white = std::slice::from_raw_parts(ptr, len);
                    possu_core::shell::icon_rgba(rgba, white)
                } else {
                    None
                }
            } else {
                None
            }
        };
        if !old.is_null() {
            SelectObject(dc, old);
        }
        DeleteObject(bitmap);
        DeleteDC(dc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_icon() {
        use windows::{
            Win32::{
                System::Com::*,
                UI::Shell::{IShellLinkW, ShellLink},
            },
            core::{HSTRING, Interface},
        };
        let _com = crate::links::Apartment::init().unwrap();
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
        let _com = crate::links::Apartment::init();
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
