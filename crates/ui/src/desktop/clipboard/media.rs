//! Small UI previews are built once on the history worker, never during animation.
use super::*;
use cpui::Bitmap;
use std::path::Path;

pub(super) struct Preview {
    symbol: Symbol,
    title: String,
    detail: String,
    kind: &'static str,
    fields: [(&'static str, String); 2],
}
enum Symbol {
    Picture(Bitmap, Bitmap),
    Files(Vec<FileIcon>),
}
#[derive(Clone, Copy)]
struct FileIcon(&'static Icon, u32, u32);
impl FileIcon {
    fn new(path: &Path, folder: bool) -> Self {
        if folder {
            return Self(&FOLDER, 0xfef3c7, 0xd97706);
        }
        match extension(path).as_str() {
            "DOC" | "DOCX" | "PDF" | "TXT" | "MD" => Self(&DESCRIPTION, 0xdbeafe, 0x2563eb),
            "FIG" | "PSD" | "SKETCH" | "SVG" => Self(&DESIGN_SERVICES, 0xf3e8ff, 0x9333ea),
            "RS" | "TS" | "JSON" | "JS" | "TOML" | "PY" => Self(&CODE_BLOCKS, 0xf1f5f9, 0x475569),
            "EXE" | "MSI" => Self(&APPS, 0xe0f2fe, 0x0284c7),
            _ => Self(&DRAFT, 0xf1f5f9, 0x64748b),
        }
    }
    fn view(self, size: f32) -> El {
        el().size(size, size)
            .radius(6.)
            .fill(rgb(self.1))
            .center()
            .child(icon(self.0, size * 0.7).color(rgb(self.2)))
    }
}
fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_uppercase()
}
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn size(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1048576 => format!("{:.1} KB", n as f64 / 1024.),
        _ => format!("{:.1} MB", n as f64 / 1048576.),
    }
}
// Only the display buffer is composited. The clipboard retains original RGBA.
fn picture(image: &clipboard::Image, w: u32, h: u32, cover: bool) -> Bitmap {
    let (iw, ih) = (image.width as f32, image.height as f32);
    let (sx, sy) = (w as f32 / iw, h as f32 / ih);
    let scale = if cover { sx.max(sy) } else { sx.min(sy) };
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let px = ((x as f32 + 0.5 - w as f32 / 2.) / scale + iw / 2.).floor();
            let py = ((y as f32 + 0.5 - h as f32 / 2.) / scale + ih / 2.).floor();
            let bg = if (x / 8 + y / 8) % 2 == 0 {
                245u32
            } else {
                227
            };
            if px >= 0. && py >= 0. && px < iw && py < ih {
                let start = (py as usize * image.width as usize + px as usize) * 4;
                let pixel = &image.rgba[start..start + 4];
                let alpha = u32::from(pixel[3]);
                for c in &pixel[..3] {
                    data.push(((u32::from(*c) * alpha + bg * (255 - alpha) + 127) / 255) as u8);
                }
            } else {
                data.extend([bg as u8; 3]);
            }
            data.push(255);
        }
    }
    Bitmap::from_rgba(w, h, data).unwrap()
}
impl Preview {
    pub fn prepare(item: &Item) -> Option<Self> {
        match &item.content {
            Content::Text(_) => None,
            Content::Image(image) => {
                let dimensions = format!("{}×{}", image.width, image.height);
                let bytes = size(image.rgba.len() as u64);
                Some(Self {
                    symbol: Symbol::Picture(
                        picture(image, 32, 32, true),
                        picture(image, 264, 90, false),
                    ),
                    title: "剪贴板图片".into(),
                    detail: format!("{dimensions} · {bytes}"),
                    kind: "图片记录",
                    fields: [("分辨率", dimensions), ("像素数据", bytes)],
                })
            }
            Content::Files(paths) => {
                let first = paths.first()?;
                let mut icons = Vec::new();
                let mut folders = 0;
                let mut total = Some(0u64);
                for path in paths {
                    // Avoid walking directories or accessing UNC shares for previews.
                    let meta = if path.is_absolute()
                        && !path.as_os_str().as_encoded_bytes().starts_with(br"\\")
                    {
                        path.symlink_metadata().ok()
                    } else {
                        None
                    };
                    let folder = meta.as_ref().is_some_and(|m| m.is_dir());
                    folders += usize::from(folder);
                    total = total.and_then(|n| n.checked_add(meta?.len()));
                    if icons.len() < 4 {
                        icons.push(FileIcon::new(path, folder));
                    }
                }
                let bytes = total.map(size).unwrap_or_else(|| "未知".into());
                let n = paths.len();
                let (kind, title, detail, fields) = if n > 1 {
                    let summary = if folders > 0 {
                        "含文件夹".to_owned()
                    } else {
                        bytes
                    };
                    (
                        "多项文件",
                        format!("{}（及另外 {} 项）", name(first), n - 1),
                        format!("{n} 个项目 · {summary}"),
                        [("项目数量", format!("{n} 项")), ("总大小", summary)],
                    )
                } else if folders > 0 {
                    (
                        "文件夹记录",
                        name(first),
                        "文件夹".into(),
                        [("项目数量", "1 项".into()), ("类型", "文件夹".into())],
                    )
                } else {
                    let ext = extension(first);
                    let ext = if ext.is_empty() { "文件".into() } else { ext };
                    (
                        "文件记录",
                        name(first),
                        format!("{bytes} · {ext}"),
                        [("文件大小", bytes), ("文件类型", ext)],
                    )
                };
                Some(Self {
                    symbol: Symbol::Files(icons),
                    title,
                    detail,
                    kind,
                    fields,
                })
            }
        }
    }
    pub fn row(&self, item: El, t: Theme, anim: motion::Row, time: &str) -> El {
        let tile = match &self.symbol {
            Symbol::Picture(thumb, _) => el()
                .size(32., 32.)
                .clip_rounded(6.)
                .border(1., t.line)
                .child(el().size(32., 32.).pixels(thumb)),
            Symbol::Files(icons) if icons.len() > 1 => {
                FileIcon(&FOLDER, 0xfce7f3, 0xdb2777).view(32.)
            }
            Symbol::Files(icons) => icons[0].view(32.),
        };
        item.child(anim.icon(tile, 32.)).child(
            col()
                .grow(1.)
                .gap(4.)
                .child(label(&self.title, 13., 500., t.ink))
                .child(label(format!("{time} · {}", self.detail), 11., 400., t.sub)),
        )
    }
    pub fn pane(&self, pane: El, t: Theme, item: &Item, qr: Option<&str>) -> El {
        let mut preview = col()
            .h(92.)
            .w_full()
            .fill(t.bg)
            .radius(7.)
            .border(1., t.line)
            .gap(5.);
        match (&self.symbol, &item.content) {
            (Symbol::Picture(_, image), _) => {
                preview = preview
                    .center()
                    .clip_rounded(7.)
                    .child(el().size(264., 90.).pixels(image))
            }
            (Symbol::Files(icons), Content::Files(paths)) if paths.len() == 1 => {
                preview = preview
                    .padding(8.)
                    .scroll()
                    .child(row().w_full().center().child(icons[0].view(48.)))
                    .child(t.body(&self.title).w_full())
                    .child(
                        t.small(paths[0].display().to_string())
                            .w_full()
                            .wrap_anywhere(),
                    );
            }
            (Symbol::Files(icons), Content::Files(paths)) => {
                preview = preview.padding(6.).scroll();
                for (ico, path) in icons.iter().zip(paths) {
                    preview = preview.child(
                        row()
                            .w_full()
                            .h(22.)
                            .center_y()
                            .gap(6.)
                            .child(ico.view(16.))
                            .child(t.small(name(path)).grow(1.)),
                    );
                }
                if paths.len() > icons.len() {
                    preview = preview
                        .child(t.small(format!("… 及另外 {} 个项目", paths.len() - icons.len())));
                }
            }
            _ => unreachable!(),
        }
        let mut cards = row().w_full().gap(8.);
        for (title, value) in &self.fields {
            cards = cards.child(
                col()
                    .grow(1.)
                    .padding(7.)
                    .fill(t.bg)
                    .radius(6.)
                    .child(t.small(*title))
                    .child(t.body(value)),
            );
        }
        if let Some(text) = qr {
            cards = row()
                .h(46.)
                .w_full()
                .center_y()
                .gap(6.)
                .fill(t.bg)
                .radius(6.)
                .child(
                    col()
                        .grow(1.)
                        .h(44.)
                        .scroll()
                        .child(t.small(text).w_full().wrap_anywhere()),
                )
                .child(
                    t.button("复制二维码文本", Launcher::copy_clip_qr)
                        .key("copy-qr"),
                );
        }
        pane.gap(5.)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        row()
                            .px(8.)
                            .h(23.)
                            .radius(12.)
                            .fill(t.selected)
                            .center_y()
                            .child(label(self.kind, 12., 600., t.accent)),
                    )
                    .child(spacer())
                    .child(t.small(&item.time)),
            )
            .child(preview)
            .child(cards)
            .child(spacer())
            .child(t.rule())
    }
}
