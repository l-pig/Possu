//! A single directory, independent of indexed roots, exclusions and app grouping.
use super::{Entry, Kind, classify, stamp};
use std::{fs, io, path::Path};

pub struct Listing {
    pub folder: Entry,
    pub children: Vec<Entry>,
    pub partial: bool,
}

fn entry(path: &Path, meta: &fs::Metadata, kind: Kind) -> Entry {
    let mut e = Entry::new(path.to_owned(), kind);
    e.name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    e.modified = stamp(possu_platform::metadata::modified(meta));
    e.bytes = meta.len();
    e
}

impl Listing {
    pub fn read(path: &Path, cancel: impl Fn() -> bool) -> io::Result<Self> {
        let meta = path.symlink_metadata()?;
        if !meta.is_dir() || !possu_files::attributes(&meta).can_read() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut data = Self {
            folder: entry(path, &meta, Kind::Folder),
            children: vec![],
            partial: false,
        };
        for item in fs::read_dir(path)? {
            if cancel() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let Ok((child, meta)) = item.and_then(|child| child.metadata().map(|m| (child, m)))
            else {
                data.partial = true;
                continue;
            };
            let path = child.path();
            let kind = classify(&child.file_name(), meta.is_dir());
            let kind = if kind == Kind::App
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                && possu_files::attributes(&meta).can_read()
            {
                use possu_files::links::{Shortcut, inspect};
                match inspect(&path) {
                    Some(Shortcut::Folder) => Kind::Folder,
                    Some(Shortcut::File) => Kind::File,
                    _ => kind,
                }
            } else {
                kind
            };
            data.children.push(entry(&path, &meta, kind));
        }
        data.children
            .sort_by_cached_key(|e| (e.kind != Kind::Folder, e.name.to_lowercase()));
        Ok(data)
    }

    pub fn filter(&self, query: &str) -> Vec<usize> {
        let needle = query.trim().to_lowercase();
        self.children
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                (needle.is_empty() || e.name.to_lowercase().contains(&needle)).then_some(i)
            })
            .collect()
    }
}

#[test]
fn one_level_preserves_names_and_filters_literally() {
    let path = std::env::temp_dir().join(format!("possu-dir-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    fs::create_dir(path.join("资料")).unwrap();
    fs::write(path.join("资料/inner.txt"), b"hidden").unwrap();
    fs::write(path.join("A.exe"), b"x").unwrap();
    fs::write(path.join("a[1].md"), b"xx").unwrap();
    let list = Listing::read(&path, || false).unwrap();
    assert_eq!(list.children.len(), 3);
    assert_eq!(list.children[0].name, "资料");
    assert_eq!(list.filter(".EXE"), [1]);
    assert_eq!(list.filter("[1]"), [2]);
    assert!(list.filter("inner").is_empty());
    assert!(Listing::read(&path, || true).is_err());
    assert!(Listing::read(&path.join("A.exe"), || false).is_err());
    fs::remove_dir_all(path).unwrap();
}
