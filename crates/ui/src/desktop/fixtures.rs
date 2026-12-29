//! Isolated visual regression data. No shell registrations or personal files.
use super::*;
pub fn screen() -> String {
    std::env::var("POSSU_SCREEN").unwrap_or_default()
}
pub fn size() -> (f32, f32) {
    match screen().as_str() {
        "preview" => (880., 512.),
        "clips" => (720., 476.),
        "resources" | "low-memory" | "general" | "index" | "keys" | "appearance" => (1024., 760.),
        _ => (680., 516.),
    }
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
    match screen().as_str() {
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
        "clips" => s.clips.fixture(),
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
