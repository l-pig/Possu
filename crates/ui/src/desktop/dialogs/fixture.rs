//! Original Stitch file picker example data, isolated from the user's folders.
use super::*;
use possu_platform::shell::Volume;

pub(in crate::desktop) struct Scene(pub(in crate::desktop) Picker);

impl Scene {
    pub(in crate::desktop) fn new() -> Self {
        let dir = PathBuf::from("D:/工作区/2025项目归档/设计规范");
        let mut places: Vec<Place> = ["桌面", "下载", "文档", "图片", "录屏"]
            .into_iter()
            .map(|name| (name, PathBuf::from(name), None))
            .collect();
        for (letter, name, used) in [
            ("C", "本地磁盘", 0.68),
            ("D", "工作区", 0.42),
            ("E", "归档盘", 0.81),
        ] {
            places.push((
                "磁盘",
                PathBuf::from(format!("{letter}:/")),
                Some(Volume {
                    name: name.into(),
                    used: Some(used),
                }),
            ));
        }
        let entries = [
            ("01_品牌视觉规范", "2025-02-20 10:15", "—"),
            ("02_截图与贴图资源", "2025-02-22 18:40", "—"),
            ("Possu_界面规范_v2.4.png", "2025-02-24 14:30", "2.4 MB"),
            ("Possu_演示录屏_01.mp4", "2025-02-23 16:05", "18.6 MB"),
            ("Q1_产品需求文档.docx", "2025-02-19 09:42", "1.2 MB"),
            ("config_release.json", "2025-02-18 11:20", "14 KB"),
        ]
        .into_iter()
        .map(|(name, modified, size)| Entry {
            path: dir.join(name),
            name: name.into(),
            dir: size == "—",
            modified: modified.into(),
            size: size.into(),
        })
        .collect();
        Self(Picker {
            mode: Mode::Open,
            dir,
            address: r"D:\工作区\2025项目归档\设计规范".into(),
            places,
            entries,
            visible: (0..6).collect(),
            selected: Some(2),
            name: "Possu_界面规范_v2.4.png".into(),
            extension: "png",
            back: vec![PathBuf::from("D:/")],
            forward: vec![],
            dark: Some(false),
            filter: String::new(),
            disks: None,
            pending: None,
            reveal: false,
            focus: None,
            error: String::new(),
            overwrite: None,
            replace: false,
            result: None,
        })
    }
}
impl cpui::App for Scene {
    fn ui(&mut self, ui: &mut cpui::Ui) {
        ui.set_text_antialias(cpui::TextAntialias::Grayscale);
        if ui.window_size().0 <= SIZE.0 {
            self.0.ui(ui, false);
            return;
        }
        // Match the surrounding artboard from picker.html at native device scale.
        ui.container(
            cpui::Style::column()
                .fill()
                .items_center()
                .justify_center()
                .bg(cpui::Color::hex(0xffffff)),
        )
        .children(|ui| {
            ui.container(
                cpui::Style::column()
                    .size(SIZE.0, SIZE.1)
                    .rounded(12)
                    .overflow_hidden(),
            )
            .children(|ui| self.0.ui(ui, false));
        });
    }
}
