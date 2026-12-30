//! Stage everything before asking the launcher to stop. Commit by removing pending last.
use super::*;
use std::{io::Write, thread, time::Duration};

pub const WORK: &str = ".possu-update";

pub fn checked(root: &Path, name: &str) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for part in name.split('/') {
        path.push(part);
        match path.symlink_metadata() {
            Ok(meta) if !possu_platform::metadata::attributes(&meta).can_read() => {
                return Err(format!("拒绝通过重解析点更新 {}", path.display()).into());
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(path)
}
pub fn lock(root: &Path, name: &str) -> Result<File> {
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(checked(root, name)?)?;
    f.try_lock().map_err(|_| "程序正在使用文件，请稍后重试")?;
    Ok(f)
}
fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn move_file(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to.parent().unwrap())?;
    for i in 0..20 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if i < 19 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(format!("无法替换 {}，{e}", to.display()).into()),
        }
    }
    unreachable!()
}
pub struct Plan {
    pub replace: Vec<String>,
    pub remove: Vec<String>,
}
impl Plan {
    pub fn build(root: &Path, old: &Release, new: &Release) -> Result<Self> {
        let mut plan = Self {
            replace: vec![],
            remove: vec![],
        };
        for (name, b) in &new.files {
            let path = checked(root, name)?;
            if !matches_blob(&path, b)? {
                if path.try_exists()? && !old.files.contains_key(name) {
                    return Err(format!("新增文件与本地文件冲突 {name}").into());
                }
                plan.replace.push(name.clone());
            }
        }
        for (name, b) in &old.files {
            if !new.files.contains_key(name) && matches_blob(&checked(root, name)?, b)? {
                plan.remove.push(name.clone())
            }
        }
        Ok(plan)
    }

    pub fn stage(
        &self,
        work: &Path,
        source: &Source,
        old: &[u8],
        next: &[u8],
        release: &Release,
    ) -> Result<()> {
        fs::create_dir(work)?;
        save(&work.join("before"), old)?;
        save(&work.join("after"), next)?;
        for name in &self.replace {
            println!("下载 {name}");
            let path = work.join("next").join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            source.download(&release.files[name], &path)?;
        }
        fs::create_dir_all(work.join("next"))?;
        save(&work.join("next").join(INSTALLED), next)
    }
    pub fn apply(
        &self,
        root: &Path,
        release: &Release,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let work = root.join(WORK);
        save(&work.join("pending"), b"1")?;
        for name in self
            .remove
            .iter()
            .map(String::as_str)
            .chain(self.replace.iter().map(String::as_str))
            .chain([INSTALLED])
        {
            let path = checked(root, name)?;
            if path.try_exists()? {
                if !path.is_file() {
                    return Err("目标不是普通文件".into());
                }
                move_file(&path, &checked(&work, &format!("old/{name}"))?)?;
            } else {
                let marker = checked(&work, &format!("added/{name}"))?;
                fs::create_dir_all(marker.parent().unwrap())?;
                save(&marker, b"")?;
            }
            if name == INSTALLED || release.files.contains_key(name) {
                move_file(&checked(&work, &format!("next/{name}"))?, &path)?;
            }
        }
        for (name, b) in &release.files {
            if !matches_blob(&checked(root, name)?, b)? {
                return Err(format!("安装校验失败 {name}").into());
            }
        }
        validate()?;
        fs::remove_file(work.join("pending"))?;
        Ok(())
    }
}

// Remove the ownership marker last. An in-use old updater may only be
// removable on the next launch, and cleanup must then be safe to repeat.
pub fn cleanup(work: &Path, public: &[u8]) -> Result<()> {
    let before = checked(work, "before")?;
    if work.read_dir()?.next().is_none() {
        fs::remove_dir(work)?;
        return Ok(());
    }
    parse(&read_manifest(&before)?, public)?;
    for name in ["next", "old", "added", "failed"] {
        let p = checked(work, name)?;
        if p.try_exists()? {
            fs::remove_dir_all(p)?
        }
    }
    let after = checked(work, "after")?;
    if after.try_exists()? {
        fs::remove_file(after)?
    }
    fs::remove_file(before)?;
    fs::remove_dir(work)?;
    Ok(())
}

pub fn rollback(root: &Path, public: &[u8]) -> Result<()> {
    let work = checked(root, WORK)?;
    if !checked(&work, "pending")?.try_exists()? {
        return Ok(());
    }
    let old = parse(&read_manifest(&checked(&work, "before")?)?, public)?;
    let new = parse(&read_manifest(&checked(&work, "after")?)?, public)?;
    let paths = old
        .files
        .keys()
        .chain(new.files.keys())
        .map(String::as_str)
        .chain([INSTALLED])
        .collect::<std::collections::BTreeSet<_>>();
    for name in paths {
        let backup = checked(&work, &format!("old/{name}"))?;
        let target = checked(root, name)?;
        if backup.try_exists()? {
            if target.try_exists()? {
                move_file(&target, &checked(&work, &format!("failed/{name}"))?)?
            }
            move_file(&backup, &target)?;
        } else if checked(&work, &format!("added/{name}"))?.try_exists()? && target.try_exists()? {
            move_file(&target, &checked(&work, &format!("failed/{name}"))?)?;
        }
    }
    fs::remove_file(work.join("pending"))?;
    Ok(())
}

pub fn stop(root: &Path, old: &Release) -> Result<(File, bool)> {
    if let Ok(f) = lock(root, ".running.lock") {
        return Ok((f, false));
    }
    let exe = checked(root, APP)?;
    if !matches_blob(&exe, &old.files[APP])? {
        return Err("请先退出 Possu，再修复主程序".into());
    }
    let status = Command::new(exe).arg("--prepare-update").status()?;
    if status.code() != Some(10) {
        return Err("请关闭仍在运行的 Possu 工具窗口后重试".into());
    }
    for _ in 0..100 {
        if let Ok(f) = lock(root, ".running.lock") {
            return Ok((f, true));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("等待退出超时，请结束录屏、截图或贴图后再试".into())
}
