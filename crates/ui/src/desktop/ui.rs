use super::*;
use icons::*;

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub ink: Color,
    pub sub: Color,
    pub line: Color,
    pub accent: Color,
    pub selected: Color,
    pub panel: Color,
    pub bg: Color,
    pub dark: bool,
}
pub fn native_theme(dark: bool) -> cpui::Theme {
    let base = if dark {
        cpui::Theme::dark()
    } else {
        cpui::Theme::light()
    };
    cpui::Theme {
        accent_hover: rgb(brand::BRAND_HOVER),
        accent_foreground: rgb(brand::ON_BRAND),
        ..base.with_accent(rgb(brand::BRAND))
    }
}
pub fn rgb(n: u32) -> Color {
    Color::hex(n)
}
pub fn label(t: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(t.into())
        .font(TextStyle::new(size, weight))
        .color(color)
}
pub fn logo(size: f32) -> El {
    static BRAND: std::sync::LazyLock<cpui::Bitmap> = std::sync::LazyLock::new(|| {
        cpui::Bitmap::from_png(possu_core::asset!("assets/possu.png")).expect("embedded Possu logo")
    });
    // Keep the outer container for the launcher's settings click target.
    el().size(size, size)
        .center()
        .child(el().size(size, size).pixels(&BRAND))
}
impl Theme {
    pub fn new(dark: bool) -> Self {
        let c = |l, d| rgb(if dark { d } else { l });
        Self {
            ink: c(0x191c1e, 0xf2f4f6),
            sub: c(0x434655, 0xb8bdcf),
            line: c(0xdaddeb, 0x414758),
            accent: c(brand::ACCENT_LIGHT, brand::ACCENT_DARK),
            selected: c(brand::SELECTED_LIGHT, brand::SELECTED_DARK),
            panel: c(0xffffff, 0x222631),
            bg: c(0xf5f7f9, 0x191c23),
            dark,
        }
    }
    pub fn body(self, v: impl Into<String>) -> El {
        label(v, 14., 500., self.ink)
    }
    pub fn small(self, v: impl Into<String>) -> El {
        label(v, 12., 400., self.sub)
    }
    pub fn key(self, v: impl Into<String>) -> El {
        let v = v.into();
        let (face, edge, base) = if self.dark {
            (0x303646, 0x596177, 0x10131b)
        } else {
            (0xf3f4f7, 0xcbd0e0, 0xbac1d6)
        };
        let legend = label(&v, 12., 500., self.ink);
        // Leave two logical pixels of the base visible under the key face.
        col().h(26.).radius(4.).fill(rgb(base)).child(
            row()
                .h(24.)
                .px(9.)
                .center()
                .radius(4.)
                .fill(rgb(face))
                .border(1., rgb(edge))
                .child(legend),
        )
    }
    pub fn button(self, v: impl Into<String>, f: impl Fn(&mut Launcher, &mut Tx) + 'static) -> El {
        row()
            .h(34.)
            .px(10.)
            .gap(6.)
            .radius(7.)
            .center()
            .hover(self.selected)
            .press(self.accent.alpha(0.16))
            .child(label(v, 13., 500., self.accent))
            .on_press(f)
    }
    pub fn touch(
        self,
        g: &'static Icon,
        hint: &str,
        f: impl Fn(&mut Launcher, &mut Tx) + 'static,
    ) -> El {
        el().size(30., 30.)
            .label(hint.to_owned())
            .radius(6.)
            .center()
            .hover(self.selected)
            .press(self.line)
            .child(icon(g, 17.).color(self.sub))
            .on_press(f)
    }
    pub fn rule(self) -> El {
        el().w_full().h(1.).fill(self.line)
    }
    pub fn surface(self) -> El {
        col()
            .w_full()
            .radius(12.)
            .fill(self.panel)
            .border(1., self.line)
    }
    pub fn hint(self, k: &str, v: &str) -> El {
        row()
            .center_y()
            .gap(5.)
            .child(self.key(k))
            .child(self.small(v))
    }
}

pub fn glyph(e: &Entry) -> &'static Icon {
    let ext = e
        .path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match e.kind {
        Kind::Folder => &FOLDER,
        Kind::App => {
            let n = e.name.to_lowercase();
            if n.contains("code") {
                &CODE
            } else if n.contains("figma") || n.contains("设计") {
                &DESIGN_SERVICES
            } else if n.contains("terminal") || n.contains("终端") {
                &TERMINAL
            } else {
                &APPS
            }
        }
        Kind::File => match ext.as_str() {
            "pdf" => &PICTURE_AS_PDF,
            "xlsx" | "xls" | "csv" => &TABLE_CHART,
            "docx" | "doc" | "txt" | "md" => &DESCRIPTION,
            "rs" | "js" | "py" | "toml" => &CODE_BLOCKS,
            _ => &DRAFT,
        },
    }
}

fn file_icon(s: &Launcher, t: Theme, e: &Entry, active: bool, preview: bool, size: f32) -> El {
    {
        if let Some(pixels) = s.shell_icons.get(e) {
            let side = if size > 32. { 32. } else { 24. };
            return el()
                .size(size, size)
                .center()
                .child(el().size(side, side).pixels(pixels));
        }
        if s.shell_icons.generic_file(e)
            && let Some(ext) = e.path.extension().and_then(|v| v.to_str())
            && !ext.is_empty()
            && ext.len() <= 4
            && ext.bytes().all(|v| v.is_ascii_alphanumeric())
        {
            return el()
                .size(size, size)
                .center()
                .radius(7.)
                .fill(t.accent.alpha(0.09))
                .child(label(
                    ext.to_ascii_uppercase(),
                    if ext.len() == 4 { 9. } else { 11. },
                    650.,
                    t.accent,
                ));
        }
    }
    let g = glyph(e);
    let col = if preview {
        match g.name {
            "picture_as_pdf" => rgb(0xe04444),
            "folder" => rgb(0xdd621b),
            _ => t.accent,
        }
    } else if active {
        t.accent
    } else {
        t.sub
    };
    el().size(size, size)
        .radius(8.)
        .center()
        .fill(if preview {
            col.alpha(0.12)
        } else if active {
            t.panel
        } else {
            t.bg
        })
        .border(1., if preview { col.alpha(0.15) } else { t.line })
        .child(icon(g, size * 0.56).color(col))
}
// The row already scales as a unit. Keep the typesetting stable during selection.
fn result_label(name: &str, color: Color) -> El {
    label(name, 13.5, 600., color).h(19.).center_y()
}

fn result_subtitle(text: impl Into<String>, t: Theme) -> El {
    label(text, 11.5, 400., t.sub)
}

fn title(s: &Launcher, t: Theme, e: &Entry) -> El {
    let mut name = result_label(&e.name, t.ink);
    let q = s.query.text.trim();
    if !q.is_empty()
        && let Some(start) = e.name.to_lowercase().find(&q.to_lowercase())
        && e.name.get(start..start + q.len()).is_some()
    {
        name = name.highlight(start, start + q.len(), t.accent);
    }
    name
}
const CLIP_PLACEHOLDER: &str = "输入关键词筛选历史记录或执行命令…";
pub(super) fn field(s: &Launcher, t: Theme) -> El {
    if s.clips.bin_open() {
        // The frozen backdrop has no editable fields or input callbacks.
        let query = &s.query.text;
        return label(
            if query.is_empty() {
                CLIP_PLACEHOLDER
            } else {
                query
            },
            17.,
            500.,
            if query.is_empty() { t.sub } else { t.ink },
        )
        .grow(1.);
    }
    text_input(
        &s.query,
        TextStyle::new(if s.browser.is_some() { 14. } else { 17. }, 500.),
    )
    .key("search")
    .label("搜索")
    .grow(1.)
    .color(t.ink)
    .placeholder(
        if s.browser.is_some() {
            "筛选当前目录…"
        } else if s.transform.is_some() {
            "输入待转换的文本…"
        } else if s.clips.active {
            CLIP_PLACEHOLDER
        } else {
            "搜索应用、文件和文件夹 · 支持 *.rs、?、regex:、glob:"
        },
        t.sub,
    )
    .on_edit(|s: &mut Launcher| &mut s.query)
    .on_input_change(|s: &mut Launcher, tx| {
        if s.browser.is_some() {
            s.filter_dir(None, tx);
        } else if s.clips.active {
            s.clips.filter(&s.query.text);
        } else {
            let preview = s.preview;
            if !s.transform_input() {
                s.search();
            }
            if preview != s.preview {
                s.sync_size(tx);
            }
        }
        tx.scroll_into_view("first");
    })
}
pub fn header(s: &Launcher, t: Theme) -> El {
    let mut h = row()
        .key("header")
        .w_full()
        .h(if s.browser.is_some() {
            58.
        } else if s.preview {
            50.
        } else {
            56.
        })
        .px(16.)
        .gap(10.)
        .center_y()
        .window_drag();
    if let Some(b) = &s.browser {
        return directory_header(s, b, t, h);
    }
    if s.preview {
        return h
            .child(icon(&SEARCH, 20.).key("preview-search").color(t.accent))
            .child(field(s, t))
            .child(
                label(
                    format!(
                        "{} 个匹配",
                        s.matches.iter().sum::<usize>() + s.command_count()
                    ),
                    12.,
                    500.,
                    t.accent,
                )
                .key("matches"),
            )
            .child(
                t.key("Esc")
                    .key("collapse")
                    .on_press(Launcher::toggle_preview),
            );
    }
    h = h.child(
        logo(32.)
            .key("brand")
            .label("偏好设置")
            .on_press(Launcher::show_settings),
    );
    if s.clips.active {
        return h
            .child(label("剪贴板与命令", 13., 550., t.accent).key("clip-title"))
            .child(field(s, t))
            .child(t.key(&s.prefs.keys[1]).key("clip-hotkey"));
    }
    h = h.child(field(s, t));
    let mode = match s.search_mode {
        SearchMode::Text => None,
        SearchMode::Regex => Some("正则"),
        SearchMode::Wildcard => Some("通配符"),
        SearchMode::SimilarApp => Some("近似应用"),
    };
    if let Some(mode) = mode
        && s.smart.is_empty()
    {
        h = h.child(
            row()
                .key("pattern-mode")
                .h(24.)
                .px(8.)
                .radius(12.)
                .center_y()
                .fill(t.accent.alpha(0.10))
                .child(label(mode, 12., 500., t.accent)),
        );
    }
    if !s.query.text.is_empty() {
        h = h.child(t.touch(&CLOSE, "清空搜索", Launcher::clear).key("clear"));
    }
    if s.tab != 0 {
        h = h.child(
            t.button(format!("{}  ×", TABS[s.tab].0), |s, tx| {
                s.select_tab(0, tx)
            })
            .key("filter"),
        );
    }
    h.child(
        t.touch(&HISTORY, "剪贴板与命令", Launcher::open_clips)
            .key("history"),
    )
    .child(
        t.touch(&SETTINGS, "偏好设置", Launcher::show_settings)
            .key("settings"),
    )
    .child(
        if let Some((&i, reason)) = s.binding_errors.iter().min_by_key(|(i, _)| *i) {
            t.button(format!("{} · {}", s.prefs.keys[i], reason), |s, tx| {
                s.enter_settings(2, tx);
            })
        } else {
            t.key(&s.prefs.keys[0])
        }
        .key("activation"),
    )
}
fn filters(s: &Launcher, t: Theme, motion: &motion::Motion) -> El {
    let pill = motion.pill();
    let mut track = row()
        .key("filters")
        .h(40.)
        .padding(4.)
        .radius(8.)
        .fill(if t.dark { t.bg } else { rgb(0xeef2f6) })
        .child(
            el().absolute()
                .left(4. + pill.x)
                .top((40. - pill.height) / 2.)
                .size(pill.width, pill.height)
                .radius(6.)
                .fill(rgb(brand::BRAND)),
        );
    for (i, (name, _)) in TABS.iter().enumerate() {
        let active = i == s.tab;
        let tab = motion::Pill::at(i);
        let center = tab.x + tab.width / 2.;
        let color = if (pill.x..pill.x + pill.width).contains(&center) {
            rgb(brand::ON_BRAND)
        } else {
            t.sub
        };
        track = track.child(
            row()
                .key(format!("tab-{i}"))
                .label(format!("Ctrl+{i}"))
                .size(tab.width, 32.)
                .center()
                .gap(7.)
                .radius(6.)
                .child(label(*name, 13., if active { 600. } else { 500. }, color))
                .child(
                    el().size(42., 18.)
                        .radius(9.)
                        .center()
                        .fill(color.alpha(0.15))
                        .child(label(format!("Ctrl+{i}"), 11., 600., color)),
                )
                .on_press(move |s: &mut Launcher, tx: &mut Tx| {
                    if s.tab != i {
                        s.select_tab(i, tx)
                    }
                }),
        );
    }
    row().h(56.).w_full().center().child(track)
}

fn results(s: &Launcher, t: Theme, motion: &motion::Motion) -> El {
    let mut list = col()
        .key(if s.preview { "preview-list" } else { "results" })
        .w_full()
        .grow(1.)
        .padding(8.)
        .px(16.)
        .gap(3.)
        .scroll()
        .child(el().key("first").h(1.));
    let commands = s.command_count();
    if !s.smart.is_empty() {
        list = list.child(row().h(28.).px(10.).center_y().child(t.small("智能识别")));
        for (pos, entry) in s.smart.iter().enumerate() {
            let anim = motion.row(pos);
            let active = s.selected == pos;
            let calc = entry.tool == "calc";
            let extended = entry.tab.is_some();
            let height = if entry.expanded {
                154.
            } else if extended {
                50.
            } else {
                55.
            };
            let subtitle = if let Some(tab) = entry.tab {
                format!(
                    "{} · {} {}",
                    entry.detail,
                    s.prefs.keys[2],
                    if entry.expanded { "收起预览" } else { tab }
                )
            } else if let Some(other) = &entry.alternate {
                format!(
                    "{} · {} {other}",
                    entry.label,
                    if entry.label == "Unix 秒" {
                        "毫秒"
                    } else {
                        "秒"
                    }
                )
            } else {
                format!(
                    "{} · {}",
                    s.query.text.chars().take(64).collect::<String>(),
                    entry.label
                )
            };
            let value = entry
                .value
                .split_whitespace()
                .take(50)
                .collect::<Vec<_>>()
                .join(" ");
            let title = if calc || matches!(entry.tool, "unit" | "fx" | "radix") {
                format!("= {value}")
            } else {
                value
            };
            let glyph = if let Some(color) = entry.swatch {
                el().size(24., 24.)
                    .radius(6.)
                    .fill(rgb(color))
                    .border(1., t.line)
            } else {
                icon(
                    super::transform::tool_icon(&format!("possu.text.{}", entry.tool)),
                    24.,
                )
                .color(if active { t.accent } else { t.sub })
            };
            let mut content = col().grow(1.).gap(1.);
            if extended {
                let mut heading = row().w_full().center_y().gap(7.);
                let badge = row()
                    .px(7.)
                    .h(19.)
                    .radius(6.)
                    .fill(if t.dark { t.panel } else { rgb(0xffeaf2) })
                    .child(label(entry.label, 11., 500., t.accent).center_y());
                if !entry.expanded {
                    heading = heading.child(
                        label(
                            title.chars().take(96).collect::<String>(),
                            14.5,
                            700.,
                            if entry.tool == "regex" {
                                t.accent
                            } else {
                                t.ink
                            },
                        )
                        .max_w(440.)
                        .h(20.),
                    );
                }
                content = content.child(heading.child(badge));
                if entry.expanded {
                    content = content.child(
                        col()
                            .w_full()
                            .h(100.)
                            .scroll()
                            .child(t.body(&entry.value).w_full().wrap_anywhere()),
                    );
                }
            } else {
                content = content.child(if calc {
                    label(title, 20., 600., t.ink)
                } else {
                    result_label(&title, t.ink)
                });
            }
            content = content.child(result_subtitle(subtitle, t).h(16.));
            let mut item = row()
                .key(format!("smart-{pos}"))
                .w_full()
                .h(height)
                .gap(10.)
                .center_y()
                .radius(8.)
                .fill(t.selected.alpha(t.selected.a * anim.fill))
                .hover(t.selected)
                .child(anim.bar(rgb(0xe11d74)))
                .child(anim.icon(glyph, 24.))
                .child(content);
            if active {
                item = item
                    .child(anim.hint(t.key(if entry.tool == "url" {
                        "Enter 打开"
                    } else {
                        "Enter 复制结果"
                    })))
                    .child(el().w(2.));
            }
            list = list.child(motion.item(
                pos,
                s,
                height,
                item.on_press(move |s: &mut Launcher, tx: &mut Tx| {
                    s.selected = pos;
                    s.open(tx);
                }),
            ));
        }
    }
    if !s.commands().is_empty() {
        list = list.child(row().h(28.).px(10.).center_y().child(t.small("快捷命令")));
        use crate::commands::Command;
        for (pos, cmd) in s.commands().iter().enumerate() {
            let (glyph, name, hint, enter) = match cmd {
                Command::Recordings => (
                    &HISTORY,
                    "录屏历史",
                    "预览、裁剪、复制或导出本地录屏".to_string(),
                    "↵ 打开",
                ),
                Command::Screenshot => (
                    &CROP,
                    "屏幕截图",
                    "框选、标注、复制、保存或置顶贴图".to_string(),
                    "↵ 截图",
                ),
                Command::Ruler => (
                    &STRAIGHTEN,
                    "屏幕测距尺",
                    "隐藏启动器并全屏测距，拖拽两点测量物理像素".to_string(),
                    "↵ 测距",
                ),
                Command::Sampler => (
                    &COLORIZE,
                    "屏幕取色器",
                    "隐藏启动器并全屏取色，点击直接复制 HEX 并退出".to_string(),
                    "↵ 取色",
                ),
                Command::Clipboard => (
                    &HISTORY,
                    "查看剪贴板历史",
                    format!("查看本次会话记录 · {}", s.prefs.keys[1]),
                    "↵ 打开",
                ),
            };
            let active = s.selected == pos;
            let anim = motion.row(pos);
            let mut item = row()
                .w_full()
                .h(55.)
                .gap(10.)
                .center_y()
                .radius(8.)
                .fill(t.selected.alpha(t.selected.a * anim.fill))
                .hover(t.selected)
                .press(t.line)
                .child(anim.bar(rgb(brand::BRAND)))
                .child(anim.icon(
                    icon(glyph, 24.).color(if active { t.accent } else { t.sub }),
                    24.,
                ))
                .child(
                    col()
                        .grow(1.)
                        .gap(1.)
                        .child(result_label(name, t.ink))
                        .child(result_subtitle(hint, t)),
                );
            if active {
                item = item.child(anim.hint(t.key(enter))).child(el().w(2.));
            }
            list = list.child(motion.item(
                pos,
                s,
                55.,
                item.on_press(move |s: &mut Launcher, tx: &mut Tx| {
                    s.selected = pos;
                    s.open(tx);
                }),
            ));
        }
    }
    if let Some(message) = s.query_error {
        return list
            .child(el().h(110.))
            .child(
                row()
                    .w_full()
                    .center()
                    .child(icon(&TERMINAL, 32.).color(t.accent)),
            )
            .child(row().w_full().h(48.).center().child(t.body(message)))
            .child(
                row()
                    .w_full()
                    .center()
                    .child(t.button("清空搜索", Launcher::clear)),
            );
    }
    if commands == 0 && s.hits.is_empty() {
        return list
            .child(el().h(110.))
            .child(
                row()
                    .w_full()
                    .center()
                    .child(icon(&SEARCH, 32.).color(t.sub)),
            )
            .child(row().w_full().h(48.).center().child(t.body(if s.searching {
                "正在搜索…"
            } else if s.loading {
                "正在建立索引…"
            } else if s.query.text.trim().is_empty() && s.tab == 0 {
                "输入关键词搜索已索引的应用、文件和文件夹"
            } else {
                "没有匹配的结果"
            })))
            .child(
                row()
                    .w_full()
                    .center()
                    .child(t.button("清空搜索", Launcher::clear))
                    .child(t.button("刷新索引", |s, _| s.refresh())),
            );
    }
    for (pos, &i) in s.hits.iter().enumerate() {
        let e = &s.entries[i];
        let pos = pos + commands;
        let active = pos == s.selected;
        if !s.preview && (pos == commands || s.group(i) != s.group(s.hits[pos - commands - 1])) {
            let group = s.group(i);
            let tab = if group == 0 { 4 } else { group };
            let count = s.matches[group];
            let expanded = s.tab != 0;
            let more = count > possu_search::overview_limits(s.matches)[group]
                && s.matches.iter().filter(|&&n| n > 0).count() > 1;
            let mut heading = row()
                .key(format!("group-{tab}"))
                .w_full()
                .h(25.)
                .px(8.)
                .gap(7.)
                .center_y()
                .radius(5.)
                .hover(t.selected)
                .child(label(TABS[tab].0, 12., 600., t.sub))
                .child(t.small(count.to_string()))
                .child(spacer());
            if expanded || more {
                heading = heading.child(label(
                    if expanded {
                        "返回全部  Ctrl+0".to_owned()
                    } else {
                        format!("查看更多  Ctrl+{tab}")
                    },
                    12.,
                    500.,
                    t.accent,
                ));
            }
            if count > PAGE_SIZE && !more {
                let page = s.page;
                let pages = count.div_ceil(PAGE_SIZE);
                let mut bar = row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(
                        heading
                            .w(315.)
                            .on_press(move |s: &mut Launcher, tx: &mut Tx| {
                                s.select_tab(if expanded { 0 } else { tab }, tx)
                            }),
                    );
                if page > 0 {
                    bar = bar.child(t.button("上一页", move |s, tx| {
                        s.request_page(page - 1);
                        tx.focus("search", false);
                    }));
                }
                bar = bar.child(t.small(format!("{}/{}", page + 1, pages)));
                if page + 1 < pages {
                    bar = bar.child(t.button("下一页", move |s, tx| {
                        s.request_page(page + 1);
                        tx.focus("search", false);
                    }));
                }
                list = list.child(bar);
            } else {
                list = list.child(heading.on_press(move |s: &mut Launcher, tx: &mut Tx| {
                    s.select_tab(if expanded { 0 } else { tab }, tx)
                }));
            }
        }
        let anim = motion.row(pos);
        let path = e.path.display().to_string();
        let mut subtitle = result_subtitle(&path, t).w_full();
        let mut heading = title(s, t, e);
        if !s.preview
            && let Some(badge) = s.conflict_label(i)
        {
            let accent = if active && !t.dark {
                rgb(0xc81e6e)
            } else if active {
                t.accent
            } else {
                t.ink
            };
            let chip = row()
                .max_w(210.)
                .px(7.)
                .h(18.)
                .radius(5.)
                .center_y()
                .fill(if active {
                    t.accent.alpha(0.10)
                } else if t.dark {
                    t.bg
                } else {
                    rgb(0xf1f5f9)
                })
                .border(1., if active { t.accent.alpha(0.25) } else { t.line })
                .child(label(
                    &badge,
                    11.,
                    500.,
                    if active { accent } else { t.sub },
                ));

            if !badge.is_empty()
                && let Some(parent) = e.path.parent()
                && let Some(start) = parent.to_string_lossy().rfind(&badge)
            {
                subtitle = subtitle.highlight(start, start + badge.len(), accent);
            }
            heading = row().w_full().center_y().gap(8.).child(heading).child(chip);
        }
        let info = col().grow(1.).gap(1.).child(heading).child(subtitle);
        let fill = if s.preview { t.panel } else { t.selected };
        let height = if s.prefs.compact {
            43.
        } else if s.preview {
            55.
        } else {
            49.
        };
        let mut item = row()
            .w_full()
            .h(height)
            .gap(10.)
            .center_y()
            .radius(8.)
            .fill(fill.alpha(fill.a * anim.fill))
            .border(1., rgb(brand::BRAND).alpha(0.32 * anim.fill))
            .hover(t.selected)
            .press(t.line)
            .child(anim.bar(rgb(brand::BRAND)))
            .child(anim.icon(file_icon(s, t, e, active, s.preview, 32.), 32.))
            .child(info);
        if active && s.preview && e.kind == Kind::Folder {
            item = item.child(t.touch(&ARROW_FORWARD, "进入目录", Launcher::enter_dir));
        } else if active {
            item = item
                .child(
                    anim.hint(
                        t.key(if s.preview { "↵" } else { "↵ 打开" })
                            .key("open-cue"),
                    ),
                )
                .child(el().w(2.).key("end-space"));
        }
        list = list.child(motion.item(
            pos,
            s,
            height,
            item.on_press(move |s: &mut Launcher, tx: &mut Tx| {
                let already = s.selected == pos;
                s.selected = pos;
                s.update_preview();
                if s.preview && s.entries[i].kind == Kind::Folder {
                    if tx.double_click {
                        s.enter_dir(tx);
                    }
                } else if !s.preview || already {
                    s.open(tx);
                }
                tx.focus("search", false);
            }),
        ));
    }
    list
}

fn folder_info(s: &Launcher, t: Theme) -> El {
    let data = &s.folder_summary;
    let title = match s.preview_size.as_deref() {
        None => "正在读取…".to_string(),
        Some("—") => "无法读取该目录".into(),
        Some(v) if v.contains("部分") => format!(
            "含 {} 个子文件夹、{} 个文件（部分）",
            data.folders, data.files
        ),
        _ if data.files + data.folders == 0 => "当前目录为空".into(),
        _ => format!("包含 {} 个子文件夹、{} 个文件", data.folders, data.files),
    };
    let mut pane = t
        .surface()
        .h(if s.browser.is_some() { 116. } else { 105. })
        .padding(9.)
        .gap(2.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(t.small(title))
                .child(spacer())
                .child(label("预览", 11., 500., t.accent)),
        );
    for (name, bytes) in &data.samples {
        let kind = if bytes.is_none() {
            Kind::Folder
        } else {
            Kind::File
        };
        let item = Entry::new(name.into(), kind);
        pane = pane.child(
            row()
                .h(if s.browser.is_some() { 24. } else { 21. })
                .center_y()
                .gap(6.)
                .w_full()
                .child(icon(glyph(&item), 16.).color(t.accent))
                .child(label(name, 12., 500., t.ink).grow(1.))
                .child(
                    t.small(
                        bytes
                            .map(possu_files::size_label)
                            .unwrap_or_else(|| "文件夹".into()),
                    ),
                ),
        );
    }
    pane
}

fn details(s: &Launcher, t: Theme, e: &Entry, motion: &mut motion::Motion) -> El {
    let mut pane = (if s.browser.is_some() {
        col().grow(1.)
    } else {
        col().w(484.)
    })
    .h_full()
    .padding(16.)
    .gap(if s.browser.is_some() { 5. } else { 9. });
    let info = col()
        .w_full()
        .gap(9.)
        .child(
            row()
                .w_full()
                .gap(12.)
                .center_y()
                .child(file_icon(s, t, e, true, true, 44.))
                .child(
                    col()
                        .grow(1.)
                        .gap(5.)
                        .child(label(
                            &e.name,
                            if s.browser.is_some() { 17. } else { 13.5 },
                            600.,
                            t.ink,
                        ))
                        .child(
                            row()
                                .gap(5.)
                                .center_y()
                                .child(icon(&HARD_DRIVE, 15.).color(t.sub))
                                .child(t.small(
                                    s.preview_size.clone().unwrap_or_else(|| e.size_label()),
                                ))
                                .child(icon(&SCHEDULE, 15.).color(t.sub))
                                .child(t.small(e.modified.clone())),
                        ),
                ),
        )
        .child(
            t.small(e.path.display().to_string())
                .label(e.path.display().to_string()),
        )
        .child(if e.kind == Kind::Folder {
            folder_info(s, t)
        } else {
            t.surface()
                .h(if s.browser.is_some() { 88. } else { 105. })
                .padding(12.)
                .gap(7.)
                .child(
                    row()
                        .w_full()
                        .child(t.body("文档内容摘要"))
                        .child(spacer())
                        .child(
                            t.small(
                                e.path
                                    .extension()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_uppercase(),
                            ),
                        ),
                )
                .child(
                    label(
                        if e.is_shortcut() {
                            match e.kind {
                                Kind::Folder => "文件夹快捷方式",
                                Kind::File => "文件快捷方式",
                                Kind::App => "应用程序快捷方式",
                            }
                        } else if e.kind == Kind::App {
                            "应用程序"
                        } else if s.excerpt.is_empty() {
                            "正在读取…"
                        } else {
                            &s.excerpt
                        },
                        12.,
                        400.,
                        t.ink,
                    )
                    .wrap_anywhere()
                    .h(58.)
                    .clip_rounded(0.),
                )
        });
    pane = pane.child(motion.content(info, true)).child(
        row()
            .w_full()
            .center_y()
            .child(t.body("快捷操作"))
            .child(spacer())
            .child(t.small("按数字键或组合键直接执行")),
    );
    let enter = e.kind == Kind::Folder && !s.hits.is_empty();
    if enter {
        pane = pane.child(
            row()
                .key("enter-directory")
                .w_full()
                .h(if s.browser.is_some() { 31. } else { 35. })
                .px(12.)
                .gap(8.)
                .radius(7.)
                .center_y()
                .fill(rgb(brand::BRAND))
                .hover(t.selected)
                .child(icon(&ARROW_FORWARD, 17.).color(rgb(brand::ON_BRAND)))
                .child(label("进入目录", 14., 600., rgb(brand::ON_BRAND)))
                .child(spacer())
                .child(label("双击", 12., 500., rgb(brand::ON_BRAND)))
                .child(t.key("→"))
                .on_press(Launcher::enter_dir),
        );
    }
    for (i, (g, name)) in [
        (
            &OPEN_IN_NEW,
            if e.kind == Kind::Folder {
                "在系统资源管理器中打开"
            } else {
                "打开"
            },
        ),
        (&FOLDER_OPEN, "打开所在文件夹"),
        (&CONTENT_COPY, "复制完整路径"),
        (&TERMINAL, "在终端中打开"),
        (
            &KEEP,
            if s.pinned.contains(&e.path) {
                "取消置顶"
            } else {
                "固定到置顶推荐"
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let key = if i == 0 {
            "↵"
        } else if s.prefs.disabled_keys[i - 1] {
            ""
        } else {
            &s.prefs.keys[i + 2]
        };
        let mut action = row()
            .w_full()
            .h(if s.browser.is_some() { 31. } else { 35. })
            .px(12.)
            .gap(10.)
            .radius(7.)
            .center_y()
            .fill(if i == 0 && !enter {
                t.selected
            } else {
                Color::hex(0).alpha(0.)
            })
            .hover(t.selected)
            .press(t.line)
            .child(t.small(format!("{}.", i + 1)))
            .child(icon(g, 17.).color(if i == 0 { t.accent } else { t.sub }))
            .child(t.body(name))
            .child(spacer());
        if !key.is_empty() {
            action = action.child(t.key(key));
        }
        pane =
            pane.child(action.on_press(move |s: &mut Launcher, tx: &mut Tx| s.perform(i + 1, tx)));
    }
    pane
}
fn status(s: &Launcher, t: Theme) -> El {
    if let Some((_, message)) = s.copy_feedback {
        return t.small(message);
    }
    if s.query_error.is_some() {
        t.small("请修改表达式")
    } else if s.search_mode == SearchMode::SimilarApp {
        t.small(format!("近似匹配 · {} 项", s.matches.iter().sum::<usize>()))
    } else if s.failed {
        t.small("打开失败")
    } else if !s.notice.is_empty() {
        t.small(s.notice)
    } else if s.index_asleep {
        t.small(format!(
            "{} 个结果 · 索引已释放",
            s.matches.iter().sum::<usize>() + s.command_count()
        ))
    } else if s.deferred {
        t.small("首页推荐 · 输入关键词搜索全盘")
    } else if s.loading {
        t.small(format!(
            "已索引 {} 项 · 扫描中",
            s.counts.values().sum::<usize>()
        ))
    } else {
        t.small(format!(
            "找到 {} 个结果 · {}ms",
            s.matches.iter().sum::<usize>() + s.command_count(),
            s.elapsed
        ))
    }
}

pub fn view(s: &Launcher, dark: bool, motion: &mut motion::Motion) -> El {
    let t = Theme::new(dark);
    let t = if s.settings.is_some() {
        let mut t = t;
        if !t.dark {
            t.bg = rgb(0xf7f9fb);
            t.line = rgb(0xe2e8f0);
            t.ink = rgb(0x0f172a);
            t.sub = rgb(0x475569);
        }
        motion.settings.palette(t)
    } else {
        t
    };
    // Keep the existing layered launcher outline. CPUI scales and clips the client itself.
    let radius = if cfg!(feature = "windows-integration") {
        8.
    } else {
        12.
    };
    let mut root = col()
        .key("possu")
        .w_full()
        .h_full()
        .radius(radius)
        .clip_rounded(radius)
        .border(1., t.line)
        .fill(t.panel);
    if s.transform.is_some() {
        return root.child(transform::view(s, t, motion));
    }
    let body = if let Some(section) = s.settings {
        settings::view(s, section, t, &mut motion.settings)
    } else {
        root = root.child(header(s, t)).child(t.rule().key("header-line"));
        if s.clips.active {
            super::clipboard::view(s, t, motion)
        } else {
            search_body(s, t, motion)
        }
    };
    root.child(motion.scene(body))
}

fn search_body(s: &Launcher, t: Theme, motion: &mut motion::Motion) -> El {
    let mut root = col().w_full().grow(1.);
    if let Some(b) = &s.browser {
        return directory_body(s, b, t, motion);
    }
    let list = results(s, t, motion);
    let list = if s.preview {
        list
    } else {
        root = root.child(filters(s, t, motion));
        motion.content(list, false)
    };
    let footer = row()
        .key("footer")
        .w_full()
        .h(38.)
        .px(14.)
        .gap(10.)
        .center_y()
        .fill(t.bg);
    if let Some(item) = s.smart.get(s.selected) {
        let tab = if item.expanded {
            "收起预览"
        } else if let Some(tab) = item.tab {
            tab
        } else if item.alternate.is_some() {
            "切换秒/毫秒"
        } else if item.swatch.is_some() {
            "切换格式"
        } else {
            "工具详情"
        };
        return root.child(list).child(t.rule().key("footer-line")).child(
            footer
                .child(if item.tab.is_some() && s.copy_feedback.is_none() {
                    t.small(
                        item.value
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(22)
                            .collect::<String>(),
                    )
                    .h(18.)
                    .grow(1.)
                } else {
                    status(s, t)
                })
                .child(spacer())
                .child(t.hint("↑↓", "选择"))
                .child(
                    t.hint("Ctrl+C", "复制")
                        .on_press(|s, tx| s.smart_action(tx, false)),
                )
                .child(
                    t.hint(&s.prefs.keys[2], tab)
                        .on_press(Launcher::smart_preview),
                )
                .child(
                    t.hint(
                        "Enter",
                        if item.tool == "url" {
                            "打开"
                        } else {
                            "复制并关闭"
                        },
                    )
                    .on_press(Launcher::open),
                )
                .child(t.hint("Esc", "关闭").on_press(Launcher::dismiss)),
        );
    }
    if let Some(cmd) = s.commands().get(s.selected) {
        use crate::commands::Command;
        return root.child(list).child(t.rule().key("footer-line")).child(
            footer
                .child(status(s, t))
                .child(spacer())
                .child(t.hint("↑↓", "选择"))
                .child(
                    t.hint(
                        "Enter",
                        match cmd {
                            Command::Ruler => "隐藏并测距",
                            Command::Sampler => "隐藏并取色",
                            Command::Screenshot => "直接截图",
                            Command::Clipboard | Command::Recordings => "打开",
                        },
                    )
                    .on_press(Launcher::open),
                )
                .child(t.hint("Esc", "关闭").on_press(Launcher::dismiss)),
        );
    }
    if s.preview
        && let Some(&i) = s.selected_hit()
    {
        return root.child(
            row()
                .key("detail-split")
                .w_full()
                .grow(1.)
                .child(
                    col()
                        .w(393.)
                        .h_full()
                        .fill(t.bg)
                        .child(list)
                        .child(t.rule())
                        .child(
                            footer
                                .child(t.hint("↑ ↓", "切换选中项"))
                                .child(spacer())
                                .child(status(s, t)),
                        ),
                )
                .child(el().w(1.).h_full().fill(t.line))
                .child(details(s, t, &s.entries[i], motion)),
        );
    }
    if let Some(&i) = s.selected_hit() {
        let target = if s.failed
            || !s.notice.is_empty()
            || s.copy_feedback.is_some()
            || s.search_mode == SearchMode::SimilarApp
        {
            status(s, t)
        } else {
            label(s.entries[i].path.display().to_string(), 11., 400., t.ink)
        };
        let mut footer = footer
            .child(el().size(6., 6.).radius(3.).fill(t.accent))
            .child(target.grow(1.));
        if !s.prefs.disabled_keys[1] {
            footer = footer.child(
                t.hint(&s.prefs.keys[4], "复制路径")
                    .key("copy-path")
                    .on_press(|s, tx| s.perform(3, tx)),
            );
        }
        footer = footer.child(
            t.hint(&s.prefs.keys[2], "预览")
                .on_press(Launcher::toggle_preview),
        );
        if !s.prefs.disabled_keys[0] {
            footer = footer.child(
                t.hint(&s.prefs.keys[3], "打开目录")
                    .on_press(|s, tx| s.perform(2, tx)),
            );
        }
        return root
            .child(list)
            .child(t.rule().key("footer-line"))
            .child(footer.child(t.hint("Enter", "打开").on_press(Launcher::open)));
    }
    root.child(list).child(t.rule().key("footer-line")).child(
        footer
            .child(status(s, t))
            .child(spacer())
            .child(t.hint("↑↓", "选择"))
            .child(
                t.hint(&s.prefs.keys[2], "预览/操作")
                    .on_press(Launcher::toggle_preview),
            )
            .child(
                t.hint(
                    if s.prefs.disabled_keys[0] {
                        "…"
                    } else {
                        &s.prefs.keys[3]
                    },
                    "打开所在位置",
                )
                .on_press(|s: &mut Launcher, tx: &mut Tx| s.perform(2, tx)),
            )
            .child(
                t.hint(
                    "Esc",
                    if s.query_error.is_some() {
                        "清空"
                    } else if s.tab != 0 {
                        "全部"
                    } else if !s.can_hide() {
                        "退出"
                    } else if s.tray_ready() {
                        "隐藏"
                    } else {
                        "关闭"
                    },
                )
                .on_press(|s: &mut Launcher, tx: &mut Tx| {
                    if s.query_error.is_some() {
                        s.clear(tx)
                    } else if s.tab != 0 {
                        s.select_tab(0, tx)
                    } else {
                        s.dismiss(tx)
                    }
                }),
            ),
    )
}

fn directory_header(s: &Launcher, b: &browse::Browser, t: Theme, h: El) -> El {
    let path = &b.listing.folder.path;
    let mut crumbs = row()
        .max_w(240.)
        .center_y()
        .label(path.display().to_string());
    let parents = path.ancestors().take(4).collect::<Vec<_>>();
    for (i, p) in parents.iter().enumerate().rev() {
        let target = p.to_path_buf();
        let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
        if i > 0 {
            crumbs = crumbs.child(
                t.small(name)
                    .max_w(58.)
                    .hover(t.selected)
                    .on_press(move |s, tx| s.load_dir(target, false, tx)),
            );
            if p.parent().is_some() {
                crumbs = crumbs.child(t.small(std::path::MAIN_SEPARATOR_STR));
            }
        } else {
            crumbs = crumbs.child(label(name, 13., 550., t.ink).max_w(100.));
        }
    }
    h.child(logo(28.))
        .child(
            t.touch(&ARROW_BACK, "返回上一级", Launcher::parent_dir)
                .key("dir-up"),
        )
        .child(
            row()
                .h(24.)
                .px(8.)
                .center()
                .fill(t.selected)
                .border(1., rgb(brand::BRAND))
                .radius(8.)
                .child(label("目录浏览", 12., 550., t.accent)),
        )
        .child(crumbs)
        .child(
            row()
                .grow(1.)
                .h(32.)
                .center_y()
                .px(8.)
                .gap(5.)
                .fill(t.bg)
                .border(1., t.line)
                .radius(8.)
                .child(icon(&SEARCH, 18.).color(t.sub))
                .child(field(s, t)),
        )
        .child(t.small(format!("{} 项", b.total())))
        .child(t.hint("Esc", "退出").on_press(Launcher::exit_dir))
}

fn directory_body(s: &Launcher, b: &browse::Browser, t: Theme, motion: &mut motion::Motion) -> El {
    let mut list = col()
        .key("directory-list")
        .w_full()
        .grow(1.)
        .padding(8.)
        .gap(2.)
        .scroll()
        .child(el().key("first").h(1.));
    if s.hits.is_empty() {
        let empty = b.listing.children.is_empty();
        list = list
            .child(el().h(135.))
            .child(row().w_full().center().child(t.body(if empty {
                "当前目录为空".into()
            } else {
                format!("当前目录下无匹配“{}”的项目", s.query.text)
            })))
            .child(row().w_full().center().child(if empty {
                t.button("← 返回上一级", Launcher::parent_dir)
            } else {
                t.button("清空筛选", |s, tx| {
                    s.query.clear();
                    s.filter_dir(None, tx)
                })
            }));
    }
    if b.offset > 0 {
        list = list.child(t.button("上一页", |s, tx| {
            if let Some(b) = &s.browser {
                s.dir_page(b.offset - 1, tx)
            }
        }));
    }
    for (pos, &i) in s.hits.iter().enumerate() {
        let e = &s.entries[i];
        let active = s.selected == pos;
        let color = if active { t.accent } else { t.sub };
        let sub = if e.is_shortcut() {
            "快捷方式".into()
        } else if e.kind == Kind::Folder {
            if active
                && b.expanded
                && s.preview_size
                    .as_deref()
                    .is_some_and(|v| v != "—" && !v.contains("部分"))
            {
                format!(
                    "文件夹 · {} 项",
                    s.folder_summary.folders + s.folder_summary.files
                )
            } else {
                "文件夹".into()
            }
        } else {
            format!(
                "{} · {}",
                e.path
                    .extension()
                    .map(|v| v.to_string_lossy().to_uppercase())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "文件".into()),
                e.size_label()
            )
        };
        let mut item = row()
            .key(format!("result-{pos}"))
            .w_full()
            .h(56.)
            .center_y()
            .gap(9.)
            .radius(8.)
            .hover(t.selected)
            .fill(if active { t.selected } else { t.panel })
            .child(el().size(3., 46.).radius(2.).fill(if active {
                rgb(brand::BRAND)
            } else {
                t.panel
            }))
            .child(icon(glyph(e), 20.).color(color))
            .child(
                col()
                    .grow(1.)
                    .gap(2.)
                    .child(title(s, t, e))
                    .child(t.small(sub)),
            )
            .on_press(move |s, tx| {
                if s.selected != pos {
                    s.selected = pos;
                    s.update_preview();
                }
                if tx.double_click {
                    if s.entries[i].kind == Kind::Folder {
                        s.enter_dir(tx)
                    } else {
                        s.open(tx)
                    }
                }
                tx.focus("search", false);
            });
        if active && e.kind == Kind::Folder {
            item = item.child(t.touch(&ARROW_FORWARD, "进入目录", Launcher::enter_dir));
        }
        list = list.child(item);
    }
    if b.offset + s.hits.len() < b.total() {
        list = list.child(t.button("下一页", |s, tx| {
            if let Some(b) = &s.browser {
                s.dir_page(b.offset + PAGE_SIZE, tx)
            }
        }));
    }
    let show = b.expanded && s.selected_hit().is_some();
    let left = if show {
        col().w(s.page_size().0 * 0.44)
    } else {
        col().grow(1.)
    };
    let mut body = row().grow(1.).w_full().child(left.h_full().child(list));
    if show && let Some(&i) = s.selected_hit() {
        body = body.child(el().w(1.).h_full().fill(t.line)).child(details(
            s,
            t,
            &s.entries[i],
            motion,
        ));
    }
    let mut footer = row()
        .key("footer")
        .w_full()
        .h(39.)
        .px(14.)
        .gap(14.)
        .center()
        .fill(t.bg)
        .child(t.hint("←", "上一级").on_press(Launcher::parent_dir))
        .child(t.hint("→", "进入目录").on_press(Launcher::enter_dir))
        .child(t.hint("↑ ↓", "选择"))
        .child(
            t.hint(&s.prefs.keys[2], "预览")
                .on_press(Launcher::toggle_preview),
        )
        .child(t.hint("Enter", "系统打开").on_press(Launcher::open))
        .child(t.hint("Esc", "退出目录浏览").on_press(Launcher::exit_dir));
    if s.failed || !s.notice.is_empty() || s.copy_feedback.is_some() {
        footer = footer.child(status(s, t))
    } else if b.listing.partial {
        footer = footer.child(t.small("部分项目不可读"))
    }
    col()
        .w_full()
        .grow(1.)
        .child(body)
        .child(t.rule())
        .child(footer)
}
