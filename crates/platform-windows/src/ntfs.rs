//! Synchronous, read-only volume operations. The raw control codes are private.
use std::{
    fs, io,
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::ERROR_HANDLE_EOF,
    Storage::FileSystem::GetVolumeInformationW,
    System::{IO::DeviceIoControl, Ioctl::*},
};
pub use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT},
    System::Ioctl::{
        USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME, USN_REASON_RENAME_OLD_NAME,
    },
};
/// Only synchronous handles opened by this module may reach DeviceIoControl.
pub struct VolumeFile(Backend);
pub mod helper;
#[cfg(feature = "index-service")]
pub mod service;
enum Backend {
    Local(fs::File),
    Reader(std::sync::Mutex<helper::Reader>),
}

pub struct Journal {
    pub id: u64,
    pub next: i64,
    pub first: i64,
    pub lowest: i64,
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn control<T>(file: &VolumeFile, code: u32, input: &T, out: &mut [u8]) -> io::Result<usize> {
    let Backend::Local(handle) = &file.0 else {
        return Err(invalid());
    };
    let mut n = 0;
    // Synchronous IO. Input is a Win32 V0 struct (or zero bytes for QUERY).
    let ok = unsafe {
        DeviceIoControl(
            handle.as_raw_handle(),
            code,
            if size_of::<T>() == 0 {
                std::ptr::null()
            } else {
                std::ptr::from_ref(input).cast()
            },
            size_of::<T>() as u32,
            out.as_mut_ptr().cast(),
            u32::try_from(out.len()).map_err(|_| invalid())?,
            &mut n,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n as usize)
}
pub fn journal(file: &VolumeFile) -> io::Result<Journal> {
    let mut buf = [0u8; 128];
    let n = match &file.0 {
        Backend::Reader(r) => helper::request(r, 0, 0, 0, &mut buf)?,
        Backend::Local(_) => control(file, FSCTL_QUERY_USN_JOURNAL, &(), &mut buf)?,
    };
    parse_journal(&buf[..n])
}

// The output buffer need not be aligned. Newer journal versions share the V0 prefix.
fn parse_journal(bytes: &[u8]) -> io::Result<Journal> {
    use std::mem::offset_of;
    if bytes.len() < size_of::<USN_JOURNAL_DATA_V0>() {
        return Err(invalid());
    }
    let field = |offset: usize| -> io::Result<[u8; 8]> {
        bytes[offset..offset + 8].try_into().map_err(|_| invalid())
    };
    Ok(Journal {
        id: u64::from_le_bytes(field(offset_of!(USN_JOURNAL_DATA_V0, UsnJournalID))?),
        next: i64::from_le_bytes(field(offset_of!(USN_JOURNAL_DATA_V0, NextUsn))?),
        first: i64::from_le_bytes(field(offset_of!(USN_JOURNAL_DATA_V0, FirstUsn))?),
        lowest: i64::from_le_bytes(field(offset_of!(USN_JOURNAL_DATA_V0, LowestValidUsn))?),
    })
}

fn open_directory(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

pub fn directory_id(path: &Path) -> io::Result<u64> {
    let file = open_directory(path)?;
    let info = winapi_util::file::information(&file)?;
    if (info.file_attributes() as u32) & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
        != FILE_ATTRIBUTE_DIRECTORY
    {
        return Err(invalid());
    }
    Ok(info.file_index())
}

pub fn open_volume(path: &Path) -> io::Result<(VolumeFile, bool, u32)> {
    if helper::enabled() {
        if path.as_os_str().encode_wide().count() != 3 {
            return Err(invalid());
        }
        return helper::spawn(path);
    }
    #[cfg(feature = "index-service")]
    if let Ok(volume) = service::connect(path) {
        return Ok(volume);
    }
    open_local(path)
}
fn open_local(path: &Path) -> io::Result<(VolumeFile, bool, u32)> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    if wide.len() != 4 || !matches!(wide[0],65..=90|97..=122) || wide[1] != 58 || wide[2] != 92 {
        return Err(invalid());
    }
    let mut name = [0u16; 32];
    let mut serial = 0;
    if unsafe {
        GetVolumeInformationW(
            wide.as_ptr(),
            null_mut(),
            0,
            &mut serial,
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            32,
        )
    } == 0
        || name[..5] != [78, 84, 70, 83, 0]
    {
        return Err(invalid());
    }
    let device = format!(r"\\.\{}:", wide[0] as u8 as char);
    let (file, unprivileged) = match fs::File::open(device) {
        Ok(file) => (file, false),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => (open_directory(path)?, true),
        Err(e) => return Err(e),
    };
    Ok((VolumeFile(Backend::Local(file)), unprivileged, serial))
}
pub fn enumerate(file: &VolumeFile, cursor: u64, out: &mut [u8]) -> io::Result<Option<usize>> {
    if let Backend::Reader(r) = &file.0 {
        return helper::request(r, 1, cursor, 0, out).map(|n| (n != 0).then_some(n));
    }
    let req = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: cursor,
        LowUsn: 0,
        HighUsn: i64::MAX,
    };
    match control(file, FSCTL_ENUM_USN_DATA, &req, out) {
        Err(e) if e.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) => Ok(None),
        result => result.map(Some),
    }
}
pub fn changes(
    file: &VolumeFile,
    unprivileged: bool,
    start: i64,
    id: u64,
    out: &mut [u8],
) -> io::Result<usize> {
    if let Backend::Reader(r) = &file.0 {
        return helper::request(r, 2, start as u64, id, out);
    }
    let req = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: start,
        ReasonMask: u32::MAX,
        UsnJournalID: id,
        ..Default::default()
    };
    let code = if unprivileged {
        FSCTL_READ_UNPRIVILEGED_USN_JOURNAL
    } else {
        FSCTL_READ_USN_JOURNAL
    };
    control(file, code, &req, out)
}

// Preserve unpaired surrogates in both journal records and cached filenames.
pub fn name_from_units(units: &[u16]) -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(units)
}
pub fn name_units(name: &std::ffi::OsStr) -> impl Iterator<Item = u16> + '_ {
    name.encode_wide()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_prefix_and_truncated_record() {
        let mut record = [0u8; 81];
        let data = &mut record[1..];
        data[0..8].copy_from_slice(&u64::MAX.to_le_bytes());
        data[8..16].copy_from_slice(&12i64.to_le_bytes());
        data[16..24].copy_from_slice(&56i64.to_le_bytes());
        data[24..32].copy_from_slice(&9i64.to_le_bytes());
        let j = parse_journal(data).unwrap();
        assert_eq!((j.id, j.first, j.next, j.lowest), (u64::MAX, 12, 56, 9));
        assert!(parse_journal(&data[..size_of::<USN_JOURNAL_DATA_V0>() - 1]).is_err());
    }
    #[test]
    fn directory_id_remains_stable_when_renamed() {
        let root = std::env::temp_dir().join(format!("possu-directory-id-{}", std::process::id()));
        let before = root.join("old");
        let after = root.join("new");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&before).unwrap();
        let id = directory_id(&before).unwrap();
        fs::rename(&before, &after).unwrap();
        assert_eq!(directory_id(&after).unwrap(), id);
        assert_ne!(directory_id(&root).unwrap(), id);
        fs::remove_dir(&after).unwrap();
        fs::remove_dir(&root).unwrap();
    }
}
