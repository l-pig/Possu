use std::path::PathBuf;

pub fn local_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub fn config_dir() -> Option<PathBuf> {
    #[cfg(feature = "desktop")]
    if let Some(root) = possu_core::resources::root() {
        return Some(root.join("UserData"));
    }
    legacy_dir()
}

pub fn legacy_dir() -> Option<PathBuf> {
    Some(local_data()?.join("Possu"))
}

pub fn preferences() -> Option<PathBuf> {
    Some(config_dir()?.join("preferences.txt"))
}

pub fn pinned_apps() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    base.is_absolute()
        .then(|| base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

use std::io;
// Preserve lone surrogates across standby handoff without exposing native string types.
pub fn encode_path(path: &std::path::Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}
pub fn decode_path(bytes: &[u8]) -> io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let (words, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let units: Vec<_> = words.iter().copied().map(u16::from_le_bytes).collect();
    Ok(std::ffi::OsString::from_wide(&units).into())
}

/// Search only absolute application locations, never the selected directory.
pub fn terminals() -> Vec<PathBuf> {
    let mut programs = Vec::new();
    if let Some(base) = local_data() {
        programs.push(base.join("Microsoft/WindowsApps/wt.exe"));
    }
    if let Some(root) = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        programs.push(root.join("System32/cmd.exe"));
    }
    programs
}

#[cfg(feature = "update-path")]
pub fn index_service_dir() -> Option<PathBuf> {
    known_folders::get_known_folder_path(known_folders::KnownFolder::ProgramFilesX64)
        .map(|p| p.join("Possu Index"))
}
