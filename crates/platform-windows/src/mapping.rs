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
