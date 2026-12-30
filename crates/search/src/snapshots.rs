//! Include legacy snapshots in disk usage even though they are never restored.
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Default)]
pub struct Sizes {
    pub files: usize,
    pub drives: BTreeMap<String, u64>,
}

impl Sizes {
    pub fn read(base: &Path) -> io::Result<Self> {
        let mut sizes = Self::default();
        let files = match fs::read_dir(base) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(sizes),
            Err(e) => return Err(e),
        };
        for file in files {
            let file = file?;
            let name = file.file_name().to_string_lossy().to_ascii_uppercase();
            if let Some(suffix) = name.get(1..)
                && matches!(suffix, ".IDX" | "-DIRECTORY.IDX" | "-VOLUME.IDX")
                && name.as_bytes()[0].is_ascii_uppercase()
                && file.file_type()?.is_file()
            {
                sizes.files += 1;
                *sizes.drives.entry(name[..1].to_owned()).or_default() += file.metadata()?.len();
            }
        }
        Ok(sizes)
    }
}

#[test]
fn counts_both_access_modes_and_legacy_once() {
    let root = std::env::temp_dir().join(format!("possu-sizes-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for name in [
        "c.idx",
        "C-directory.idx",
        "C-volume.idx",
        "D-volume.idx",
        "C-directory.idx.tmp",
        "other.idx",
    ] {
        fs::write(root.join(name), b"12").unwrap();
    }
    let sizes = Sizes::read(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(sizes.files, 4);
    assert_eq!(sizes.drives["C"], 6);
    assert_eq!(sizes.drives["D"], 2);
}
