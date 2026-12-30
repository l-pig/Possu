use super::*;

use std::{fs, io};

pub fn root() -> Result<PathBuf, String> {
    let dir = crate::paths::config_dir()
        .ok_or("无法读取本地应用目录。")?
        .join("Records");
    fs::create_dir_all(&dir).map_err(|err| format!("无法打开录屏历史。\n{err}"))?;
    Ok(dir)
}

pub fn list(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut items = Vec::new();
    for file in fs::read_dir(dir)? {
        let file = file?;
        if file.file_type()?.is_file()
            && file
                .file_name()
                .to_str()
                .is_some_and(|s| s.starts_with("Possu_Record_") && s.ends_with(".mp4"))
        {
            items.push(file.path());
        }
    }
    items.sort_unstable_by(|a, b| b.cmp(a));
    Ok(items)
}

pub fn name() -> String {
    possu_core::time::recording_name(true)
}

// Only completed MP4s appear in history. Never replace another session's video.
pub fn commit(dir: &Path, staged: &Path) -> Result<PathBuf, String> {
    let path = dir.join(name());
    tempfile::TempPath::try_from_path(staged)
        .map_err(|err| err.to_string())?
        .persist_noclobber(&path)
        .map_err(|err| {
            // The caller owns the staging directory and can retain a failed recording.
            let _ = err.path.keep();
            format!("无法加入录屏历史。\n{}", err.error)
        })?;
    Ok(path)
}

pub fn copy(path: &Path) -> bool {
    path.is_file()
        && possu_clipboard::copy_content(&possu_clipboard::Content::Files(vec![path.to_owned()]))
            .is_ok()
}

pub fn save_region(file: &Path, r: Area) {
    use std::io::Write;
    if let Ok(mut out) = fs::File::create_new(file.with_extension("region")) {
        let _ = write!(out, "{} {} {} {}", r.l, r.t, r.r, r.b);
    }
}

pub fn region(file: &Path) -> Option<Area> {
    let s = fs::read_to_string(file.with_extension("region")).ok()?;
    let mut it = s.split_whitespace();
    Some(Area {
        l: it.next()?.parse().ok()?,
        t: it.next()?.parse().ok()?,
        r: it.next()?.parse().ok()?,
        b: it.next()?.parse().ok()?,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_only_lists_committed_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        fs::write(dir.join("else.mp4"), b"x").unwrap();
        let staging = dir.join("record.mp4");
        fs::write(&staging, b"record").unwrap();
        assert!(list(dir).unwrap().is_empty());
        let path = commit(dir, &staging).unwrap();
        assert_eq!(list(dir).unwrap(), [path]);
    }

    #[test]
    #[ignore = "uses the Windows recycle bin for a unique temporary test file"]
    fn restore_temporary_recording() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name());
        fs::write(&path, b"possu-recovery-test").unwrap();
        let item = trash2::delete_with_info(&path)
            .unwrap()
            .expect("recoverable item");
        assert!(!path.exists());
        trash2::os_limited::restore_all([item]).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"possu-recovery-test");
    }
}
