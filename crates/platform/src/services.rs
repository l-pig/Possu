//! Desktop services with no window toolkit dependencies.
use std::{io, path::PathBuf, process::Command};

pub mod shell {
    use super::*;
    #[cfg(any(feature = "desktop", feature = "native-index"))]
    pub fn fixed_drives() -> Vec<PathBuf> {
        // sysinfo enumerates fixed and removable volumes, including directory
        // mounts. Index only drive roots so mounted subtrees aren't added twice.
        use sysinfo::{DiskRefreshKind, Disks};
        let disks = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing());
        drive_roots(
            disks
                .list()
                .iter()
                .map(|disk| (disk.mount_point(), disk.is_removable())),
        )
    }
    #[cfg(any(test, feature = "desktop", feature = "native-index"))]
    fn drive_roots<'a>(mounts: impl Iterator<Item = (&'a Path, bool)>) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for (path, removable) in mounts {
            if !removable
                && let [letter, b':', b'\\'] = path.as_os_str().as_encoded_bytes()
                && letter.is_ascii_alphabetic()
            {
                roots.push(PathBuf::from(format!(
                    "{}:\\",
                    letter.to_ascii_uppercase() as char
                )));
            }
        }
        roots.sort_unstable();
        roots.dedup();
        roots
    }
    #[test]
    fn only_unique_fixed_drive_roots() {
        let mounts = [
            (r"E:\", false),
            (r"D:\", true),
            (r"c:\", false),
            (r"C:\", false),
            (r"C:\data\", false),
            (r"\\server\share\", false),
            (r"1:\", false),
        ];
        assert_eq!(
            drive_roots(mounts.into_iter().map(|(path, r)| (Path::new(path), r))),
            [PathBuf::from(r"C:\"), PathBuf::from(r"E:\")]
        );
    }
    #[cfg(all(test, any(feature = "desktop", feature = "native-index")))]
    #[test]
    #[ignore = "requires an independent list of local fixed drive roots"]
    fn enumerated_drives_match_fixture() {
        let expected = std::env::var("POSSU_TEST_FIXED_ROOTS").unwrap();
        let roots: Vec<_> = expected
            .split(';')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect();
        assert_eq!(fixed_drives(), roots);
    }
    pub fn lock_job() -> Option<fn() -> bool> {
        #[cfg(feature = "desktop")]
        {
            Some(possu_platform_windows::shell::lock_workstation)
        }
        #[cfg(not(feature = "desktop"))]
        {
            None
        }
    }

    /// The UI asks for confirmation before invoking the job. Only purge the
    /// snapshot returned by the trash provider, never a reconstructed path.
    pub fn recycle_bin_job() -> Option<fn() -> bool> {
        #[cfg(feature = "desktop")]
        {
            use trash2::os_limited::{list, purge_all};
            Some(|| list().and_then(purge_all).is_ok())
        }
        #[cfg(not(feature = "desktop"))]
        {
            None
        }
    }
    use std::path::Path;
    pub fn default_roots() -> Vec<(PathBuf, bool)> {
        #[cfg(feature = "desktop")]
        {
            let roots = possu_platform_windows::shell::default_roots();
            if !roots.is_empty() {
                return roots;
            }
        }
        let mut roots = Vec::new();
        for path in [
            dirs::desktop_dir(),
            dirs::document_dir(),
            dirs::download_dir(),
        ]
        .into_iter()
        .flatten()
        {
            if path.is_dir() && !roots.iter().any(|(p, _)| p == &path) {
                roots.push((path, false));
            }
        }
        let apps = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join("Microsoft/Windows/Start Menu/Programs"))
            .into_iter()
            .collect::<Vec<_>>();
        for path in apps
            .into_iter()
            .chain(dirs::data_dir().map(|p| p.join("Microsoft/Windows/Start Menu/Programs")))
        {
            if path.is_dir() {
                roots.push((path, true));
            }
        }
        roots
    }
    pub fn shell_open(target: &Path) -> bool {
        opener::open(target).is_ok()
    }
    pub enum TerminalError {
        Unavailable,
        Launch,
    }
    pub fn open_terminal(dir: &Path) -> Result<(), TerminalError> {
        for exe in &possu_platform_windows::paths::terminals() {
            let mut command = Command::new(exe);
            if exe.ends_with("wt.exe") {
                command.args(["-d", "."]);
            } else {
                // Disable command processor AutoRun. User paths go to current_dir only.
                command.arg("/D");
            }
            match command.current_dir(dir).spawn() {
                Ok(mut child) => {
                    std::thread::spawn(move || child.wait());
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(TerminalError::Launch),
            }
        }
        Err(TerminalError::Unavailable)
    }
    pub struct Volume {
        pub name: String,
        pub used: Option<f32>,
    }
    pub type Place = (&'static str, PathBuf, Option<Volume>);
    pub fn locations() -> Vec<Place> {
        let mut places = Vec::new();
        for (name, path) in [
            ("主目录", dirs::home_dir()),
            ("桌面", dirs::desktop_dir()),
            ("下载", dirs::download_dir()),
            ("文档", dirs::document_dir()),
            ("图片", dirs::picture_dir()),
            ("视频", dirs::video_dir()),
        ] {
            if let Some(path) = path.filter(|p| p.is_absolute()) {
                places.push((name, path, None));
            }
        }
        if let Some(dir) = crate::paths::config_dir()
            .map(|p| p.join("Records"))
            .filter(|p| p.is_dir())
        {
            places.push(("录屏", dir, None));
        }
        places
    }
    pub fn volumes() -> Vec<Place> {
        let mut places = Vec::new();
        for disk in sysinfo::Disks::new_with_refreshed_list_specifics(
            sysinfo::DiskRefreshKind::nothing().with_storage(),
        )
        .list()
        {
            let used = (disk.total_space() > 0)
                .then(|| 1.0 - disk.available_space() as f32 / disk.total_space() as f32);
            let name = disk.name().to_string_lossy().into_owned();
            places.push((
                "磁盘",
                disk.mount_point().to_owned(),
                Some(Volume { name, used }),
            ));
        }
        places
    }
}

pub mod stats {
    use possu_core::process::Counters;
    use std::time::Instant;
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    pub fn counters() -> Counters {
        let mut system = System::new();
        let pid = Pid::from_u32(std::process::id());
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_disk_usage(),
        );
        let p = system.process(pid);
        Counters {
            at: Instant::now(),
            ticks: p.map(|v| v.accumulated_cpu_time() * 10000),
            uptime: p.map(|v| v.run_time()),
            io: p.map(|v| {
                let d = v.disk_usage();
                (d.total_read_bytes, d.total_written_bytes)
            }),
        }
    }
}
