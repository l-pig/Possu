use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};

pub fn default_roots() -> Vec<(PathBuf, bool)> {
    use known_folders::{KnownFolder, get_known_folder_path};
    [
        (KnownFolder::Programs, true),
        (KnownFolder::CommonPrograms, true),
        (KnownFolder::Desktop, false),
        (KnownFolder::PublicDesktop, false),
        (KnownFolder::Documents, false),
        (KnownFolder::Downloads, false),
    ]
    .into_iter()
    .filter_map(|(folder, menu)| get_known_folder_path(folder).map(|path| (path, menu)))
    .collect()
}

pub fn fixed_drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter(|&letter| {
            let path = [letter as u16, 58, 92, 0];
            mask & (1 << (letter - b'A')) != 0
                && unsafe { GetDriveTypeW(path.as_ptr()) } == DRIVE_FIXED
        })
        .map(|letter| PathBuf::from(format!("{}:\\", letter as char)))
        .collect()
}

pub fn shell_open(target: &std::path::Path) -> bool {
    let path: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
    // ShellExecuteW reads the terminated path synchronously and returns a status code.
    unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            path.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

pub fn lock_workstation() -> bool {
    unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() != 0 }
}
pub fn empty_recycle_bin() -> bool {
    // Let the Shell present its normal confirmation dialog.
    unsafe { SHEmptyRecycleBinW(null_mut(), null(), 0) == 0 }
}

pub(crate) fn choose(
    hwnd: windows_sys::Win32::Foundation::HWND,
    folder: bool,
) -> windows::core::Result<Option<PathBuf>> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut opts = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        if folder {
            opts |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(opts)?;
        if let Err(e) = dialog.Show(Some(windows::Win32::Foundation::HWND(hwnd))) {
            if e.code().0 == 0x800704c7u32 as i32 {
                return Ok(None);
            }
            return Err(e);
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}
