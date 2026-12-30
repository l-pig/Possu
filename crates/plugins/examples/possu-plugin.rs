//! Package developer tool. No registry or network access.
#![forbid(unsafe_code)]
use possu_plugins::package;
use possu_sdk::{Kind, Manifest};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn archive(root: &Path, dir: &Path) -> Result<PathBuf> {
    let backups = root.join("PluginBackups");
    fs::create_dir_all(&backups)?;
    let holder = tempfile::tempdir_in(&backups)?;
    let previous = holder.path().join("package");
    fs::rename(dir, &previous)?;
    let _ = holder.keep();
    Ok(previous)
}

fn install(root: &Path, source: &Path) -> Result<Option<PathBuf>> {
    let _ = package(source)?;
    let manifest = fs::read(source.join("plugin.json"))?;
    let info = Manifest::parse(&manifest)?;
    let plugins = root.join("Plugins");
    fs::create_dir_all(&plugins)?;
    if !plugins.symlink_metadata()?.is_dir() {
        return Err("invalid Plugins directory".into());
    }
    let staged = tempfile::tempdir_in(root)?;
    fs::write(staged.path().join("plugin.json"), manifest)?;
    if info.kind == Kind::Wasm {
        fs::copy(
            source.join("plugin.wasm"),
            staged.path().join("plugin.wasm"),
        )?;
    }
    let commands = package(staged.path())?;
    let dest = plugins.join(&info.id);
    for entry in plugins.read_dir()? {
        let path = entry?.path();
        if path != dest
            && let Ok(existing) = package(&path)
            && existing
                .iter()
                .any(|a| commands.iter().any(|b| a.id == b.id))
        {
            return Err("duplicate command".into());
        }
    }
    let previous = if dest.try_exists()? {
        package(&dest)?;
        if Manifest::parse(&fs::read(dest.join("plugin.json"))?)?.id != info.id {
            return Err("different package already installed".into());
        }
        Some(archive(root, &dest)?)
    } else {
        None
    };
    if let Err(e) = fs::rename(staged.path(), &dest) {
        if let Some(path) = &previous {
            fs::rename(path, &dest)
                .map_err(|err| format!("rollback failed: {err}, backup: {}", path.display()))?
        }
        return Err(e.into());
    }
    Ok(previous)
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let config = || possu_platform::paths::config_dir().ok_or("missing config directory");
    match args.as_slice() {
        [op, dir] if op == "check" => {
            for c in package(Path::new(dir))? {
                println!("{} {}", c.id, c.title)
            }
        }
        [op, dir, id, text] if op == "run" => {
            let cmd = package(Path::new(dir))?
                .into_iter()
                .find(|c| &c.id == id)
                .ok_or("unknown command")?;
            println!("{}", cmd.run(text)?)
        }
        [op, dir] if op == "build" => {
            let path = Path::new(dir);
            let wasm = wat::parse_file(path.join("plugin.wat"))?;
            fs::File::create_new(path.join("plugin.wasm"))?.write_all(&wasm)?;
            package(path)?;
        }
        [op, dir] if op == "install" => {
            if let Some(path) = install(&config()?, Path::new(dir))? {
                println!("backup {}", path.display())
            }
        }
        [op, id] if op == "disable" => {
            let root = config()?;
            let plugins = root.join("Plugins");
            if !plugins.symlink_metadata()?.is_dir() {
                return Err("invalid Plugins directory".into());
            }
            let path = plugins
                .read_dir()?
                .flatten()
                .find(|e| e.file_name() == id.as_str())
                .ok_or("package not installed")?
                .path();
            if !path.symlink_metadata()?.is_dir()
                || Manifest::parse(&fs::read(path.join("plugin.json"))?)?.id != *id
            {
                return Err("package mismatch".into());
            }
            println!("backup {}", archive(&root, &path)?.display())
        }
        _ => {
            return Err(
                "check DIR | run DIR COMMAND TEXT | build DIR | install DIR | disable ID".into(),
            );
        }
    }
    Ok(())
}

#[test]
fn offline_lifecycle() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = Path::new("../../examples/uppercase");
    let builtins = possu_plugins::registry(None).len();
    let count = || possu_plugins::registry(Some(&root.join("Plugins"))).len();
    assert_eq!(count(), builtins);
    install(root, source).unwrap();
    assert_eq!(count(), builtins + 1);
    let backup = install(root, source).unwrap().unwrap();
    assert_eq!(count(), builtins + 1);
    let bad = tempfile::tempdir().unwrap();
    fs::write(bad.path().join("plugin.json"), "{}").unwrap();
    assert!(install(root, bad.path()).is_err());
    assert_eq!(count(), builtins + 1);
    archive(root, &root.join("Plugins/org.example.text")).unwrap();
    assert_eq!(count(), builtins);
    install(root, &backup).unwrap();
    assert_eq!(count(), builtins + 1)
}
