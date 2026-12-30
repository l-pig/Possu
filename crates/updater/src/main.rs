#![forbid(unsafe_code)]
mod feed;
mod transaction;
use feed::*;
use semver::Version;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};
use transaction::*;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn confirm(message: &str) -> Result<bool> {
    print!("{message} [y/N] ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().eq_ignore_ascii_case("y"))
}

fn service_update(release: &Release) -> Result<Option<&Service>> {
    let Some(s) = &release.service else {
        return Ok(None);
    };
    let Some(dir) = possu_platform::paths::index_service_dir() else {
        return Ok(None);
    };
    if !dir.join("possu-index.exe").is_file() {
        return Ok(None);
    }
    let current = match fs::read_to_string(dir.join("version.txt")) {
        Ok(v) => Version::parse(v.trim())?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Version::new(0, 0, 0),
        Err(e) => return Err(e.into()),
    };
    Ok((Version::parse(&s.version)? > current).then_some(s))
}
fn run(interactive: bool) -> Result<()> {
    let mut local = None;
    let mut check = !interactive;
    let mut service = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--source") => local = Some(PathBuf::from(args.next().ok_or("缺少更新目录")?)),
            Some("--check") => check = true,
            Some("--apply") => check = false,
            Some("--service") => service = true,
            _ => {
                return Err(
                    "用法 PossuUpdate.exe [--check | --apply] [--source 目录] [--service]".into(),
                );
            }
        }
    }
    let exe = std::env::current_exe()?;
    let root = exe.parent().ok_or("找不到安装路径")?;
    let public = key()?;
    let _exclusive = lock(root, ".update.lock")?;
    let work = checked(root, WORK)?;
    if work.try_exists()? {
        if checked(&work, "pending")?.try_exists()? {
            let _guard = lock(root, ".running.lock")?;
            rollback(root, &public)?;
            println!("已恢复上一次中断的更新。");
        }
        cleanup(&work, &public)?;
    }
    let old_raw = read_manifest(&checked(root, INSTALLED)?)?;
    let old = parse(&old_raw, &public)?;
    println!("Possu {} · 正在检查更新…", old.version);
    let source = Source::new(local);
    let new_raw = source.manifest()?;
    let new = parse(&new_raw, &public)?;
    let version = Version::parse(&new.version)?;
    if version
        .cmp_precedence(&Version::parse(&old.version)?)
        .is_lt()
        || version
            .cmp_precedence(&Version::parse(env!("CARGO_PKG_VERSION"))?)
            .is_lt()
    {
        return Err("拒绝降级更新".into());
    }
    let plan = Plan::build(root, &old, &new)?;
    let service_offer = service_update(&new)?;
    let app_change =
        old.version != new.version || old.files != new.files || !plan.replace.is_empty();
    if !app_change && service_offer.is_none() {
        println!("已是最新版本。");
        return Ok(());
    }
    let bytes: u64 = plan.replace.iter().map(|n| new.files[n].size).sum();
    println!(
        "目标版本 {}，下载 {} 个文件（{} 字节），移除 {} 个旧文件。",
        new.version,
        plan.replace.len(),
        bytes,
        plan.remove.len()
    );
    if let Some(s) = service_offer {
        println!("可选 NTFS 服务更新 {}，需管理员授权。", s.version)
    }
    if check {
        return Ok(());
    }
    if app_change {
        if interactive
            && !confirm("更新会退出正在运行的 Possu 并重新启动，内存剪贴板历史会清空。继续吗？")?
        {
            return Ok(());
        }
        let staged = plan
            .stage(&work, &source, &old_raw, &new_raw, &new)
            .and_then(|_| stop(root, &old));
        let (guard, running) = match staged {
            Ok(v) => v,
            Err(e) => {
                let _ = cleanup(&work, &public);
                return Err(e);
            }
        };
        let applied = plan.apply(root, &new, || {
            if !Command::new(root.join(APP))
                .arg("--check-install")
                .status()?
                .success()
            {
                return Err("主程序自检失败".into());
            }
            if running {
                Command::new(root.join(APP))
                    .arg("--resume-update")
                    .spawn()?;
            }
            Ok(())
        });
        if applied.is_err() {
            rollback(root, &public)?;
            println!("已回滚本次更新。");
        }
        drop(guard);
        if running && applied.is_err() && matches_blob(&root.join(APP), &old.files[APP])? {
            Command::new(root.join(APP)).spawn()?;
        }
        // Windows keeps the old executable mapped until this process exits.
        if !work.join("old").join(UPDATER).exists() {
            cleanup(&work, &public)?;
        }
        applied?;
        println!("主程序更新完成。");
    }
    if let Some(s) = service_offer
        && (service || interactive && confirm("是否单独更新已安装的 NTFS 服务？")?)
    {
        let setup = checked(root, &format!("PossuIndex-{}.exe", s.version))?;
        if !matches_blob(&setup, &s.installer)? {
            if setup.try_exists()? {
                return Err("服务更新文件冲突，请检查安装目录".into());
            }
            if let Err(e) = source.download(&s.installer, &setup) {
                let _ = fs::remove_file(&setup);
                return Err(e);
            }
        }
        opener::open(&setup)?;
        println!("已启动服务更新向导，完成后可删除 {}", setup.display());
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    let interactive = std::env::args_os().len() == 1;
    let result = run(interactive);
    if let Err(e) = &result {
        eprintln!("更新未完成。{e}")
    }
    if interactive {
        println!("按回车键关闭。");
        let _ = io::stdin().read_line(&mut String::new());
    }
    if result.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
