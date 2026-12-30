use std::{fs::Metadata, os::windows::fs::MetadataExt};
// Stable on-disk attribute bits from std::os::windows::fs::MetadataExt.
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Directory entries and NTFS journal records carry the same attribute bits.
#[derive(Clone, Copy, Debug)]
pub struct Attributes {
    pub hidden: bool,
    pub redirected: bool,
    pub offline: bool,
}

impl Attributes {
    pub fn from_bits(bits: u32) -> Self {
        Self {
            hidden: bits & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0,
            redirected: bits & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            offline: bits & FILE_ATTRIBUTE_OFFLINE != 0,
        }
    }

    pub fn can_read(self) -> bool {
        !self.redirected && !self.offline
    }
}

pub fn attributes(meta: &Metadata) -> Attributes {
    Attributes::from_bits(meta.file_attributes())
}

pub(crate) fn is_disk_path(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// Open local metadata only. Never follow a reparse point or hydrate offline content.
pub fn open_local(path: &std::path::Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    if !is_disk_path(path) {
        return None;
    }
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && attributes(&meta).can_read()).then_some(file)
}

/// Do not read data before rejecting offline files, links and directories.
pub fn open_program(path: &std::path::Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = open_local(path)?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && attributes(&meta).can_read()).then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_and_content_access_are_independent() {
        for bits in [0, 2, 4, 6] {
            for extra in [0, 0x400, 0x1000, 0x1400] {
                let a = Attributes::from_bits(bits | extra | 0x20);
                assert_eq!(a.hidden, bits != 0);
                assert_eq!(a.redirected, extra & 0x400 != 0);
                assert_eq!(a.offline, extra & 0x1000 != 0);
                assert_eq!(a.can_read(), extra == 0);
            }
        }
    }
    #[test]
    fn directory_entries_respect_hidden_and_system_flags() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        for flags in [FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM] {
            let path = dir.path().join(flags.to_string());
            std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .attributes(flags)
                .open(&path)
                .unwrap();
            assert!(attributes(&path.symlink_metadata().unwrap()).hidden);
            assert!(open_program(&path).is_some());
        }
        for child in dir.path().read_dir().unwrap() {
            assert!(attributes(&child.unwrap().metadata().unwrap()).hidden);
        }
    }

    #[test]
    fn only_local_regular_files_are_candidates() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path();
        assert!(open_local(path).is_some());
        assert!(open_local(path.parent().unwrap()).is_none());
        assert!(open_local(std::path::Path::new("relative.exe")).is_none());
    }
}
