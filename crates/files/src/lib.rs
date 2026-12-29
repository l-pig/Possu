#![forbid(unsafe_code)]
//! File redirection checks and Windows shortcut inspection.
use std::fs;

#[cfg(windows)]
pub use possu_platform::links;

#[cfg(windows)]
pub fn redirected(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
pub fn redirected(metadata: &fs::Metadata) -> bool {
    metadata.is_symlink()
}
