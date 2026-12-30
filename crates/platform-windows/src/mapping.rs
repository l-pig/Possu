//! Immutable file-backed storage. No path, file or writable map escapes.
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE,
};
static SERIAL: AtomicU64 = AtomicU64::new(0);
pub struct IndexFile {
    file: File,
    len: usize,
}
pub type View = memmap2::Mmap;
impl IndexFile {
    pub fn create(base: &Path, bytes: &[u8]) -> io::Result<Self> {
        std::fs::create_dir_all(base)?;
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("view-{}-{serial}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .attributes(FILE_ATTRIBUTE_TEMPORARY)
            .open(path)?;
        file.write_all(bytes)?;

        Ok(Self {
            file,
            len: bytes.len(),
        })
    }
    pub fn view(&self, offset: usize, len: usize) -> io::Result<View> {
        if len == 0 || offset > self.len || len > self.len - offset {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: create_new and share_mode(0) exclude other writers. The only file
        // is private, immutable after construction and deleted on last close.
        unsafe {
            memmap2::MmapOptions::new()
                .offset(offset as u64)
                .len(len)
                .map(&self.file)
        }
    }
}

// Keep the read-only sharing restriction until after the view is unmapped.
struct MappedAsset {
    view: View,
    _file: File,
}

impl AsRef<[u8]> for MappedAsset {
    fn as_ref(&self) -> &[u8] {
        &self.view
    }
}

pub fn map_asset(path: &Path, len: usize) -> Option<Box<dyn AsRef<[u8]> + Send + Sync>> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    if len == 0 || !crate::metadata::is_disk_path(path) {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() != len as u64 || !crate::metadata::attributes(&meta).can_read()
    {
        return None;
    }
    // SAFETY: the same handle excludes writers and deletion for the view's
    // lifetime. Its length was checked after acquiring that restriction.
    let view = unsafe { memmap2::MmapOptions::new().len(len).map(&file).ok()? };
    Some(Box::new(MappedAsset { view, _file: file }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_asset_allows_readers_and_releases_after_last_view() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("font.ttf");
        let data = vec![42u8; 65536];
        std::fs::write(&path, &data).unwrap();
        assert!(map_asset(&path, 0).is_none());
        assert!(map_asset(&path, data.len() - 1).is_none());
        let a = map_asset(&path, data.len()).unwrap();
        let b = map_asset(&path, data.len()).unwrap();
        assert_eq!(a.as_ref().as_ref(), data);
        drop(a);
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        drop(b);
        std::fs::write(&path, b"updated").unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
