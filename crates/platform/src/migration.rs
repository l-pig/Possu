//! Copy only persistent Possu data. Never merge a database into an existing profile.
use crate::metadata::attributes;
use std::{fs, io, path::Path};

pub fn check_writable() -> io::Result<()> {
    let dir = crate::paths::config_dir().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    if !attributes(&dir.symlink_metadata()?).can_read() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    tempfile::NamedTempFile::new_in(dir)?.close()
}

pub fn import_legacy() -> io::Result<()> {
    let root = possu_core::resources::root().ok_or(io::ErrorKind::Unsupported)?;
    let old = possu_platform_windows::paths::legacy_dir().ok_or(io::ErrorKind::NotFound)?;
    import(&old, &root)
}

fn import(old: &Path, root: &Path) -> io::Result<()> {
    let dest = root.join("UserData");
    if dest.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if !attributes(&old.symlink_metadata()?).can_read()
        || root.canonicalize()?.starts_with(old.canonicalize()?)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let stage = tempfile::Builder::new()
        .prefix(".possu-import-")
        .tempdir_in(root)?;
    for name in [
        "preferences.txt",
        "Favorites.bin",
        "data",
        "Plugins",
        "Index",
        "Records",
    ] {
        let from = old.join(name);
        if from.try_exists()? {
            copy_entry(&from, &stage.path().join(name), 0)?;
        }
    }
    // Same-volume publish. The temporary directory cleans itself up on failure.
    fs::rename(stage.path(), dest)
}

fn copy_entry(from: &Path, to: &Path, depth: usize) -> io::Result<()> {
    let meta = from.symlink_metadata()?;
    if depth > 32 || !attributes(&meta).can_read() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_entry(&entry.path(), &to.join(entry.file_name()), depth + 1)?;
        }
    } else if meta.is_file() {
        let mut source = fs::File::open(from)?;
        let mut dest = fs::File::create_new(to)?;
        let size = io::copy(&mut source, &mut dest)?;
        dest.sync_all()?;
        if size != meta.len() || source.metadata()?.modified()? != meta.modified()? {
            return Err(io::ErrorKind::InvalidData.into());
        }
    } else {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[test]
fn migration_preserves_both_profiles_and_excludes_runtime_files() {
    let d = tempfile::tempdir().unwrap();
    let old = d.path().join("旧数据");
    let root = d.path().join("安装 目录");
    fs::create_dir_all(old.join("Plugins/test")).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(old.join("Plugins/test/plugin.json"), b"{}").unwrap();
    fs::write(old.join("preferences.txt"), b"old").unwrap();
    fs::write(old.join("launcher.lock"), []).unwrap();
    import(&old, &root).unwrap();
    let data = root.join("UserData");
    assert!(data.join("Plugins/test/plugin.json").is_file());
    assert!(!data.join("launcher.lock").exists());
    fs::write(data.join("preferences.txt"), b"new").unwrap();
    assert_eq!(
        import(&old, &root).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(data.join("preferences.txt")).unwrap(), b"new");
    assert_eq!(fs::read(old.join("preferences.txt")).unwrap(), b"old");
}
