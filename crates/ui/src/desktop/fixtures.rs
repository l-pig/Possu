//! Isolated visual regression data. No shell registrations or personal files.
use super::*;
pub fn screen() -> String {
    std::env::var("POSSU_SCREEN").unwrap_or_default()
}
pub fn populate(s: &mut Launcher) {
    if std::env::var_os("POSSU_DARK_FIXTURE").is_some() {
        s.prefs.theme = 1;
    }
    s.mounted = true;
    s.prefs.manual = true;
    s.roots = ["Documents", "Desktop", "Downloads", "Workspace"]
        .map(|p| (PathBuf::from("C:/Demo").join(p), false))
        .to_vec();
    s.updated = "06-01 14:32".into();
    s.scan_ms = Some(1837);
    s.entries = [
        ("Figma.lnk", Kind::App),
        ("Visual Studio Code.lnk", Kind::App),
        ("Windows Terminal.lnk", Kind::App),
        ("Figma_Design_System_2025.fig", Kind::File),
        ("Q1_产品需求文档.docx", Kind::File),
        ("Figma_Assets", Kind::Folder),
    ]
    .into_iter()
    .map(|(name, k)| Entry::new(PathBuf::from("D:/Projects/Design").join(name), k))
    .collect();
    s.fixture = possu_search::Catalog::from_entries(&s.entries);
    s.search();
    let scene = screen();
    if matches!(
        scene.as_str(),
        "transform" | "transform-empty" | "timestamp" | "datetime" | "timestamp-empty"
    ) {
        s.query = TextEdit::new(
            if scene == "transform-empty" || scene == "timestamp-empty" {
                "tx:"
            } else if scene == "datetime" {
                "tx:2023-11-15 06:13:20.123"
            } else if scene == "timestamp" {
                "tx:1700000000123"
            } else {
                "tx:hello_world_test"
            },
        );
        s.transform_input();
        if matches!(scene.as_str(), "timestamp" | "datetime" | "timestamp-empty") {
            s.transform
                .as_mut()
                .unwrap()
                .select_timestamp(&s.query.text);
        }
        return;
    }
    if let Some(input) = match scene.as_str() {
        "radix" => Some("255"),
        "units" => Some("1024MB"),
        "exchange" => Some("100 USD to CNY"),
        "schedule" => Some("0 9 * * 1-5"),
        "match-text" => Some(r"re: (\d+) @ foo12bar34"),
        "calendar" => Some("2024-01-31+1个月"),
        "decode-text" => Some("5L2g5aW9"),
        "input-path" => Some(r"C:\Projects\Possu\README.md"),
        "qr-text" => Some("二维码"),
        _ => None,
    } {
        s.query = TextEdit::new(input);
        s.search();
        if scene == "qr-text" {
            s.smart = vec![possu_plugins::smart::Suggestion::qr(
                "https://example.org/qr".into(),
            )];
        }
        return;
    }
    if scene == "smart" {
        s.fixture = possu_search::Catalog::from_entries(&[Entry::new(
            PathBuf::from("D:/Projects/Calculations/15x36+20"),
            Kind::File,
        )]);
        s.query = TextEdit::new("15*36+20");
        s.search();
        return;
    }
    match scene.as_str() {
        "shortcut-kinds" => {
            let entries = [
                Entry::new(PathBuf::from("Apps").join("Possu.exe"), Kind::App),
                Entry::new(
                    PathBuf::from("Recent").join("Possu-ABC.html.lnk"),
                    Kind::File,
                ),
                Entry::new(PathBuf::from("Recent").join("Possu.lnk"), Kind::Folder),
            ];
            s.fixture = possu_search::Catalog::from_entries(&entries);
            s.query = TextEdit::new("Possu");
            s.query.focused = true;
            s.search();
            assert_eq!(s.matches, [0, 1, 1, 1]);
        }
        "paths" => {
            s.entries = [
                ("C:/Users/Demo/Desktop/项目助手.lnk", Kind::App),
                ("D:/Tools/项目管理.exe", Kind::App),
                ("D:/工作/项目资料/项目预算.xlsx", Kind::File),
                ("D:/工作/项目资料", Kind::Folder),
            ]
            .map(|(path, kind)| {
                Entry::new(
                    PathBuf::from(path.replace('/', std::path::MAIN_SEPARATOR_STR)),
                    kind,
                )
            })
            .into();
            s.pinned.insert(s.entries[0].path.clone());
            s.fixture = possu_search::Catalog::from_entries(&s.entries);
            s.query = TextEdit::new("项目");
            s.query.focused = true;
            s.search();
            assert_eq!(s.matches, [1, 1, 1, 1]);
        }
        "apps" => {
            s.entries = [
                "C:/Users/Alex/AppData/Local/Figma/Figma.exe",
                "C:/Users/Alex/AppData/Local/Figma/app-2.3.1/Figma.exe",
                "D:/PortableApps/Figma/Figma.exe",
                "C:/Program Files/Editor/Editor.exe",
                "C:/Users/Alex/Desktop/Editor.lnk",
                "C:/Tools/FigJam.exe",
            ]
            .map(|path| {
                Entry::new(
                    PathBuf::from(path.replace('/', std::path::MAIN_SEPARATOR_STR)),
                    Kind::App,
                )
            })
            .into();
            s.fixture = possu_search::Catalog::from_entries(&s.entries);
            s.query = TextEdit::new("*");
            s.search();
            assert_eq!(s.matches, [0, 5, 0, 0]);
        }
        "edge" => {
            s.entries = [
                "Edge/Application",
                "Edge/Application/159.0.4402.72",
                "Edge/Application/159.0.4402.78",
                "EdgeCore/159.0.4402.72",
                "EdgeCore/159.0.4402.78",
                "EdgeCore/Optimized",
            ]
            .map(|dir| {
                Entry::new(
                    PathBuf::from("C:/Program Files (x86)/Microsoft")
                        .join(dir)
                        .join("msedge.exe"),
                    Kind::App,
                )
            })
            .into();
            s.fixture = possu_search::Catalog::from_entries(&s.entries);
            s.query = TextEdit::new("m*edge");
            s.search();
            assert_eq!(s.matches, [0, 1, 0, 0]);
            assert_eq!(
                s.entries[s.hits[0]].path,
                PathBuf::from("C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe")
            );
        }
        "resources" | "low-memory" => {
            settings::resources::demo_sample(s);
            s.low_memory = screen() == "low-memory";
            s.prefs.low_memory = s.low_memory;
            s.prefs.manual = !s.low_memory;

            s.settings = Some(4);
            for (letter, n) in [("C", 235900), ("D", 192300), ("E", 35221)] {
                let p = PathBuf::from(format!("{letter}:/"));
                s.ntfs.insert(p.clone());
                s.counts.insert(p, n);
            }
        }
        "index" => s.settings = Some(1),
        "index-running" => {
            s.settings = Some(1);
            s.prefs.manual = false;
            s.updated = "12-31 13:14".into();
            s.scan_ms = Some(2595);
            s.roots.clear();
            for (drive, count) in [("C", 285033), ("D", 311125), ("E", 41342)] {
                let path = PathBuf::from(format!("{drive}:\\"));
                s.roots.push((path.clone(), false));
                s.ntfs.insert(path.clone());
                s.counts.insert(path, count);
            }
        }
        "learning" => {
            s.settings = Some(0);
            s.learning.summary = Some((0, 0));
        }
        "general" => s.settings = Some(0),
        "keys" => s.settings = Some(2),
        "appearance" => s.settings = Some(3),
        "preview" => {
            s.preview = true;
            s.query = TextEdit::new("Q1_产品");
            s.entries = [
                "Q1_产品需求文档.docx",
                "Q1_产品规划_v2.pdf",
                "Q1_产品数据表.xlsx",
                "产品设计规范",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let mut e = Entry::new(
                    PathBuf::from("D:/Projects/Design").join(name),
                    if i == 3 { Kind::Folder } else { Kind::File },
                );
                e.bytes = 2516582;
                e.modified = "今天 14:32".into();
                e
            })
            .collect();
            s.hits = (0..4).collect();
            s.excerpt="本季度核心目标围绕桌面端启动器响应速度优化与多格式文件即时预览展开。重点交付项包括毫秒级本地索引引擎升级、键盘快捷操作与工作区置顶推荐。".into();
        }
        "patterns" => {
            s.entries.push(Entry::new(
                "D:/Projects/Microsoft Edge.lnk".into(),
                Kind::App,
            ));
            s.fixture = possu_search::Catalog::from_entries(&s.entries);
            s.search();
        }
        "clips" | "clip-media" | "bin-dialog" => s.clips.fixture(),
        "screenshot" | "sampler" | "ruler" => {
            s.query = TextEdit::new(if screen() == "ruler" {
                "测距"
            } else if screen() == "sampler" {
                "取色"
            } else {
                "截图"
            });
            s.search();
            s.elapsed = 2;
        }
        _ => {
            s.query = TextEdit::new("Fig");
            s.entries.extend(
                [
                    ("Figma Agent.exe", Kind::App),
                    ("FigJam.lnk", Kind::App),
                    ("Figma Beta.lnk", Kind::App),
                    ("Figma 产品需求.docx", Kind::File),
                    ("Figma 规范.pdf", Kind::File),
                    ("Figma 归档", Kind::Folder),
                ]
                .map(|(name, kind)| {
                    Entry::new(PathBuf::from("D:/Projects/Design").join(name), kind)
                }),
            );
            s.fixture = possu_search::Catalog::from_entries(&s.entries);
            s.search();
        }
    }
}

#[cfg(feature = "windows-integration")]
pub(super) fn browse_live(handle: &AppHandle) {
    let pause = |ms| thread::sleep(std::time::Duration::from_millis(ms));
    fn press(s: &mut Launcher, tx: &mut Tx, key: Key) {
        assert!(s.key(
            &KeyEvent {
                key,
                mods: Default::default(),
                logo: false
            },
            tx
        ));
    }
    pause(320);
    handle.update(|s, tx| {
        let path = PathBuf::from(std::env::var_os("POSSU_PREVIEW_ROOT").unwrap());
        s.query = TextEdit::new("设计");
        s.entries = vec![Entry::new(path.join("config_release.json"), Kind::File), {
            let mut folder = Entry::new(path, Kind::Folder);
            folder.modified = "今天 14:30".into();
            folder
        }];
        s.hits = vec![0, 1];
        s.matches = [0, 0, 1, 1];
        s.selected = 1;
        press(s, tx, Key::Tab);
    });
    pause(1400);
    handle.update(|s, tx| {
        tx.query_selected = false;
        tx.caret = Some("设".len());
        assert!(!s.key(
            &KeyEvent {
                key: Key::Right,
                mods: Default::default(),
                logo: false
            },
            tx
        ));
        tx.caret = Some(s.query.text.len());
        press(s, tx, Key::Right)
    });
    pause(1600);
    handle.update(|s, tx| {
        assert_eq!(s.hits.len(), 6);
        press(s, tx, Key::Enter);
        assert_eq!(tx.opened.last(), Some(&s.entries[0].path));
        press(s, tx, Key::Down);
        press(s, tx, Key::Right);
    });
    pause(1500);
    handle.update(|s, tx| {
        assert!(s.hits.is_empty());
        assert!(s.selected_hit().is_some());
        press(s, tx, Key::Left);
    });
    pause(900);
    handle.update(|s, tx| {
        assert_eq!(s.selected, 1);
        s.query.text = "json".into();
        s.filter_dir(None, tx);
        assert_eq!(s.hits.len(), 1);
        assert_eq!(s.entries[0].name, "config_release.json");
        press(s, tx, Key::Tab);
        assert!(!s.browser.as_ref().unwrap().expanded);
        press(s, tx, Key::Tab);
        s.query.text = "zzzz".into();
        s.filter_dir(None, tx);
        assert!(s.selected_hit().is_none());
    });
    pause(1200);
    handle.update(|s, tx| {
        press(s, tx, Key::Escape);
        assert!(s.browser.is_none() && s.preview);
        assert_eq!(s.selected, 1);
        assert_eq!(s.query.text, "设计");
        assert_eq!(s.entries.len(), 2);
    });
    pause(1200);
}
