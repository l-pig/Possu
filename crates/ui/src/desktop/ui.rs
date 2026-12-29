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
        cpui::Bitmap::from_png(include_bytes!("../../../../assets/possu.png"))
            .expect("embedded Possu logo")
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
fn field(s: &Launcher, t: Theme) -> El {
    text_input(&s.query, TextStyle::new(17., 500.))
        .key("search")
        .label("搜索")
        .grow(1.)
        .color(t.ink)
        .placeholder(
            if s.clips.active {
                "输入关键词筛选历史记录或执行命令…"
            } else {
                "搜索应用、文件和文件夹 · 支持 *.rs、?、regex:、glob:"
            },
            t.sub,
        )
        .on_edit(|s: &mut Launcher| &mut s.query)
        .on_input_change(|s: &mut Launcher, tx| {
            if s.clips.active {
                s.clips.filter(&s.query.text);
            } else {
                let preview = s.preview;
                s.search();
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
        .h(if s.preview { 50. } else { 56. })
        .px(16.)
        .gap(10.)
        .center_y()
        .window_drag();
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
    if let Some(mode) = mode {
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
    if commands > 0 {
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
                    format!("查看 Windows 文本记录 · {}", s.prefs.keys[1]),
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
                s.preview,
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
        let mut info = col().grow(1.).gap(1.).child(title(s, t, e));
        if e.kind != Kind::App || s.preview {
            let path = e.path.parent().unwrap_or(&e.path).display().to_string();
            info = info.child(result_subtitle(
                if s.preview { e.metadata() } else { path },
                t,
            ));
        }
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
        if active {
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
            s.preview,
            height,
            item.on_press(move |s: &mut Launcher, tx: &mut Tx| {
                let already = s.selected == pos;
                s.selected = pos;
                s.update_preview();
                if !s.preview || already {
                    s.open(tx);
                }
                tx.focus("search", false);
            }),
        ));
    }
    list
}

fn details(s: &Launcher, t: Theme, e: &Entry, motion: &mut motion::Motion) -> El {
    let mut pane = col().w(484.).h_full().padding(16.).gap(9.);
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
                        .child(label(&e.name, 13.5, 600., t.ink))
                        .child(
                            row()
                                .gap(5.)
                                .center_y()
                                .child(icon(&HARD_DRIVE, 15.).color(t.sub))
                                .child(t.small(e.size_label()))
                                .child(icon(&SCHEDULE, 15.).color(t.sub))
                                .child(t.small(e.modified.clone())),
                        ),
                ),
        )
        .child(t.small(e.path.display().to_string()))
        .child(
            t.surface()
                .h(105.)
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
                        if e.kind == Kind::Folder {
                            "文件夹"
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
                ),
        );
    pane = pane.child(motion.content(info, true)).child(
        row()
            .w_full()
            .center_y()
            .child(t.body("快捷操作"))
            .child(spacer())
            .child(t.small("按数字键或组合键直接执行")),
    );
    for (i, (g, name)) in [
        (&OPEN_IN_NEW, "打开"),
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
            .h(35.)
            .px(12.)
            .gap(10.)
            .radius(7.)
            .center_y()
            .fill(if i == 0 {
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
pub(super) const WINDOW_RADIUS: f32 = 12.;

pub fn view(s: &Launcher, dark: bool, system_corners: bool, motion: &mut motion::Motion) -> El {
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
    let radius = if system_corners { 8. } else { WINDOW_RADIUS };
    let mut root = col()
        .key("possu")
        .w_full()
        .h_full()
        .radius(radius)
        .clip_rounded(radius)
        .border(1., t.line)
        .fill(t.panel);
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
