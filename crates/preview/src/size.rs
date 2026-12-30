//! Logical sizes, without reading file contents or traversing directory links.
use std::{fs, path::Path};

use possu_files::size_label;

#[derive(Default)]
pub struct FolderSummary {
    pub folders: usize,
    pub files: usize,
    pub samples: Vec<(String, Option<u64>)>,
}

pub fn measure(path: &Path, cancelled: impl Fn() -> bool) -> Option<String> {
    measure_with_summary(path, cancelled, &mut FolderSummary::default())
}

pub fn measure_with_summary(
    path: &Path,
    cancelled: impl Fn() -> bool,
    summary: &mut FolderSummary,
) -> Option<String> {
    if cancelled() {
        return None;
    }
    let target;
    let path = if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
    {
        target = possu_files::links::preview_target(path)?;
        target.as_path()
    } else {
        path
    };
    let meta = path.symlink_metadata().ok()?;
    if !possu_files::attributes(&meta).can_read() {
        return None;
    }
    if meta.is_file() {
        return Some(size_label(meta.len()));
    }
    if !meta.is_dir() {
        return None;
    }

    let mut pending = vec![fs::read_dir(path).ok()?];
    let mut folders = 0;
    let mut files = 0;
    let mut names = Vec::new();
    let mut bytes = 0u64;
    let mut partial = false;
    while let Some(dir) = pending.last_mut() {
        if cancelled() {
            return None;
        }
        let Some(item) = dir.next() else {
            pending.pop();
            continue;
        };
        let Ok((child, meta)) = item.and_then(|child| child.metadata().map(|meta| (child, meta)))
        else {
            partial = true;
            continue;
        };
        if pending.len() == 1 {
            if meta.is_dir() {
                folders += 1;
            } else {
                files += 1;
            }
            if names.len() < 3 {
                names.push((
                    child.file_name().to_string_lossy().into_owned(),
                    meta.is_file().then_some(meta.len()),
                ));
            }
        }
        if !possu_files::attributes(&meta).can_read() {
            partial = true;
        } else if meta.is_file() {
            bytes = bytes.checked_add(meta.len())?;
        } else if meta.is_dir() {
            match fs::read_dir(child.path()) {
                Ok(children) => pending.push(children),
                Err(_) => partial = true,
            }
        }
    }
    *summary = FolderSummary {
        folders,
        files,
        samples: names,
    };
    let label = size_label(bytes);
    Some(if partial {
        format!("{label}（部分）")
    } else {
        label
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_counts_nested_files_and_can_stop() {
        let path = std::env::temp_dir().join(format!("possu-preview-size-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        assert_eq!(measure(&path, || false).as_deref(), Some("0 B"));
        fs::create_dir(path.join("sub")).unwrap();
        let app = path.join("example.exe");
        fs::write(&app, [0; 1024]).unwrap();
        fs::write(path.join("sub/item.bin"), [1; 512]).unwrap();
        assert_eq!(measure(&app, || false).as_deref(), Some("1.0 KB"));
        let mut summary = FolderSummary::default();
        assert_eq!(
            measure_with_summary(&path, || false, &mut summary).as_deref(),
            Some("1.5 KB")
        );
        assert_eq!(
            (summary.folders, summary.files, summary.samples.len()),
            (1, 1, 2)
        );
        let calls = std::cell::Cell::new(0);
        assert!(
            measure(&path, || {
                calls.set(calls.get() + 1);
                calls.get() > 2
            })
            .is_none()
        );
        fs::remove_dir_all(&path).unwrap();
        assert!(measure(&path, || false).is_none());
        assert_eq!(size_label(1 << 30), "1.0 GB");
    }
}
