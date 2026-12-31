use super::super::{
    brand,
    icons::*,
    ui::{Theme, native_theme, rgb},
    widgets::{Icon, draw_picker_icon as draw_icon, fixed_title_bar},
};
use super::*;
use cpui::{Align, Color, FontWeight, Key, Response, Style, Ui};

fn row(h: f32) -> Style {
    Style::row().w_fill().h(h).gap(8).items_center()
}
fn centered() -> Style {
    Style::column().items_center().justify_center()
}
fn button(ui: &mut Ui, t: Theme, label: &str, bg: Color, fg: Color, focus: bool) -> bool {
    let mut style = centered()
        .h(32)
        .px(if bg == t.panel { 14.5 } else { 19.5 })
        .pt(1)
        .rounded(8)
        .bg(bg)
        .border(1, if bg == t.panel { t.line } else { bg });
    if focus {
        style = style.ring(2, rgb(brand::BRAND))
    }
    ui.container(style)
        .hover(|s| s.bg(bg.mix(fg, 0.09)))
        .children_with_response(|ui| {
            ui.text(label)
                .text_size(13)
                .text_color(fg)
                .font_weight(if bg == t.panel {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::SEMIBOLD
                });
        })
        .1
        .clicked()
}

fn palette(dark: bool) -> Theme {
    if dark {
        Theme {
            panel: rgb(0x2d3133),
            bg: rgb(0x2d3133),
            line: rgb(0x887178),
            sub: rgb(0xe0e3e5),
            ink: rgb(0xeff1f3),
            ..Theme::new(true)
        }
    } else {
        Theme {
            ink: rgb(0x191c1e),
            sub: rgb(0x554248),
            line: rgb(0xe0e3e5),
            accent: rgb(0xc81e6a),
            selected: rgb(0xfff0f7),
            bg: rgb(0xf2f4f6),
            ..Theme::new(false)
        }
    }
}
fn rule(ui: &mut Ui, color: Color) {
    ui.column().w_fill().h(1).bg(color).children(|_| {});
}
fn tool(ui: &mut Ui, t: Theme, g: &Icon, enabled: bool) -> bool {
    let c = if enabled {
        t.sub
    } else {
        t.sub.mix(t.panel, 0.58)
    };
    ui.container(centered().size(32, 32).rounded(8))
        .hover(|s| if enabled { s.bg(t.selected) } else { s })
        .children_with_response(|ui| {
            draw_icon(ui, g, 18., 18., c);
        })
        .1
        .clicked()
        && enabled
}
fn input(
    ui: &mut Ui,
    t: Theme,
    value: &mut String,
    hint: &str,
    focus: bool,
    icon: Option<&Icon>,
) -> Response {
    let address = icon.is_some_and(|g| g.name == FOLDER.name);
    let r = ui
        .container(
            row(32.)
                .gap(if address { 8 } else { 6 })
                .px(if icon.is_none() { 9 } else { 11 })
                .bg(if icon.is_some() { t.bg } else { t.panel })
                .border(
                    1,
                    if !t.dark && icon.is_some() {
                        rgb(0xe4e7e8)
                    } else {
                        t.line
                    },
                )
                .rounded(8),
        )
        .focus_within(|s| {
            s.border(1, rgb(brand::BRAND))
                .ring(2, t.panel.mix(rgb(brand::BRAND), 0.3))
        })
        .font(BODY)
        .text_color(t.ink)
        .text_size(14)
        .children(|ui| {
            if let Some(g) = icon {
                draw_icon(ui, g, 16., 16., if address { t.accent } else { t.sub });
            }
            let r = ui
                .text_input(value)
                .w_fill()
                .unframed()
                .placeholder(hint)
                .response();
            if address {
                ui.container(
                    centered()
                        .h(20)
                        .px(9)
                        .bg(t.panel)
                        .rounded(4)
                        .border(1, t.line),
                )
                .children(|ui| {
                    ui.text("Ctrl+L")
                        .font(LABEL)
                        .text_size(11)
                        .text_color(t.sub);
                });
            }
            r
        });
    if focus {
        ui.request_repaint();
        ui.focus(&r);
        ui.select_text(&r, 0..value.len());
    }
    r
}
fn mark(ui: &mut Ui, warning: bool, dark: bool) {
    let (bg, fg) = if warning {
        (0xfef3c7, 0xd97706)
    } else if dark {
        (0x482834, 0xf87171)
    } else {
        (0xfef2f2, 0xdc2626)
    };
    ui.container(centered().size(34, 34).rounded(10).bg(rgb(bg)))
        .children(|ui| {
            ui.text("!").text_color(rgb(fg)).text_size(22);
        });
}
impl Picker {
    pub(in crate::desktop) fn ui(&mut self, ui: &mut Ui, default_dark: bool) {
        // Avoid LCD colour fringes in small labels and on mixed-DPI monitors.
        ui.set_text_antialias(cpui::TextAntialias::Grayscale);
        self.poll();
        if self.pending.is_some() || self.disks.is_some() {
            ui.request_repaint_after(Duration::from_millis(40));
        }
        let dark = self.dark.unwrap_or(default_dark);
        let t = palette(dark);
        let theme = cpui::Theme {
            font_size: 13.,
            font_size_sm: 12.,
            control_height: 32.,
            radius: 8.,
            foreground: t.ink,
            muted_foreground: if dark { t.sub } else { rgb(0x887178) },
            border: t.line,
            surface: t.panel,
            background: t.panel,
            ..native_theme(dark)
        };
        ui.with_theme(theme, |ui| {
            ui.container(centered().fill().bg(t.bg)).children(|ui| {
                if let Some(path) = self.overwrite.clone() {
                    self.confirm(ui, t, &path);
                    return;
                }
                ui.container(
                    Style::column()
                        .size(
                            ui.window_size().0.min(SIZE.0),
                            ui.window_size().1.min(SIZE.1),
                        )
                        .p(1)
                        .rounded(12)
                        .bg(t.panel)
                        .border(1, if t.dark { rgb(0x334155) } else { t.line })
                        .overflow_hidden(),
                )
                .font(BODY)
                .children(|ui| {
                    self.browser(ui, t);
                });
            });
        });
    }
    fn browser(&mut self, ui: &mut Ui, t: Theme) {
        let (title, action) = match self.mode {
            Mode::Open => ("选择文件", "打开"),
            Mode::Folder => ("选择文件夹", "选择文件夹"),
            Mode::Save("png") => ("保存截图", "保存"),
            Mode::Save(_) => ("保存录屏", "保存"),
        };
        if ui.take_key(Key::Escape) {
            self.result = Some(None);
            return;
        }
        if ui
            .input()
            .shortcuts
            .iter()
            .any(|s| s.mods.ctrl && matches!(s.key, cpui::KeyCode::Char('l' | 'L')))
        {
            self.focus = Some(Focus::Address);
        }
        let focus = self.focus.take();
        let enter = ui.key_pressed(Key::Enter);

        ui.container(row(47.).px(16).gap(6)).children(|ui| {
            fixed_title_bar(ui, Style::row().fill().items_center().gap(10)).children_with_response(
                |ui| {
                    ui.container(
                        centered()
                            .size(28, 28)
                            .rounded(8)
                            .bg(t.selected)
                            .border(1, t.panel.mix(rgb(brand::BRAND), 0.5)),
                    )
                    .children(|ui| draw_icon(ui, &FOLDER_OPEN, 18., 18., t.accent));
                    ui.text(title)
                        .letter_spacing(-0.5)
                        .text_color(t.ink)
                        .text_size(15)
                        .font_weight(FontWeight::SEMIBOLD);
                },
            );
            if ui
                .container(Style::row().items_center().gap(6).h(32).px(10).rounded(8))
                .hover(|s| s.bg(t.line.mix(t.bg, 0.6)))
                .children_with_response(|ui| {
                    draw_icon(
                        ui,
                        if t.dark { &LIGHT_MODE } else { &DARK_MODE },
                        17.,
                        17.,
                        t.sub,
                    );
                    ui.text(if t.dark { "浅色" } else { "深色" })
                        .text_size(13)
                        .text_color(t.sub);
                })
                .1
                .clicked()
            {
                self.dark = Some(!t.dark);
                ui.request_repaint();
            }
            if tool(ui, t, &CLOSE, true) {
                self.result = Some(None);
            }
        });
        rule(ui, if t.dark { t.line } else { rgb(0xe9ebed) });
        let (addr, filter) = ui.container(row(51.).pt(1).px(16).gap(10)).children(|ui| {
            ui.container(Style::row().items_center().gap(4))
                .children(|ui| {
                    if tool(ui, t, &ARROW_BACK, !self.back.is_empty()) {
                        self.history(true)
                    }
                    if tool(ui, t, &ARROW_FORWARD, !self.forward.is_empty()) {
                        self.history(false)
                    }
                    if tool(ui, t, &ARROW_UPWARD, self.dir.parent().is_some()) {
                        self.up()
                    }
                    if tool(ui, t, &REFRESH, true) || ui.take_key(Key::F5) {
                        self.load(self.dir.clone())
                    }
                });
            let a = input(
                ui,
                t,
                &mut self.address,
                "输入路径",
                focus == Some(Focus::Address),
                Some(&FOLDER),
            );
            let f = ui.column().w(192).children(|ui| {
                input(
                    ui,
                    t,
                    &mut self.filter,
                    "筛选当前目录...",
                    false,
                    Some(&SEARCH),
                )
            });
            if f.changed() {
                self.refilter()
            }
            (a, f)
        });
        rule(ui, if t.dark { t.line } else { rgb(0xe9ebed) });
        ui.container(Style::row().fill()).children(|ui| {
            self.sidebar(ui, t);
            self.files(ui, t);
        });
        rule(ui, if t.dark { t.line } else { rgb(0xe6e9eb) });
        let footer = if t.dark { t.bg } else { rgb(0xf6f7f9) };
        let name = ui
            .container(row(45.).pt(7).px(16).gap(10).bg(footer))
            .children(|ui| {
                ui.text(if self.mode == Mode::Folder {
                    "当前文件夹路径："
                } else {
                    "文件名："
                })
                .text_size(13)
                .text_color(t.ink);
                let r = input(
                    ui,
                    t,
                    &mut self.name,
                    "请输入文件名",
                    focus == Some(Focus::Name),
                    None,
                );
                if r.changed() {
                    self.selected = None;
                    self.error.clear();
                }
                let opts = [
                    ("", "所有文件 (*.*)"),
                    ("png", "PNG 图像 (*.png)"),
                    ("mp4", "MP4 视频 (*.mp4)"),
                    ("docx;json", "文档与配置 (*.docx;*.json)"),
                ];
                match self.mode {
                    Mode::Open => {
                        if ui.select(&mut self.extension, &opts).w(192).changed() {
                            self.refilter()
                        }
                    }
                    Mode::Save(ext) => {
                        ui.container(
                            Style::row()
                                .size(192, 32)
                                .px(10)
                                .items_center()
                                .bg(t.panel)
                                .rounded(8)
                                .border(1, t.line),
                        )
                        .children(|ui| {
                            ui.text(if ext == "png" { opts[1].1 } else { opts[2].1 })
                                .text_size(12)
                                .text_color(t.sub);
                        });
                    }
                    _ => {}
                }
                r
            });
        let mut ok = false;
        ui.container(row(42.).px(16).pb(10).bg(footer))
            .children(|ui| {
                if self.error.is_empty() {
                    ui.text("↑↓ 选择  ·  Enter 打开  ·  Backspace 上级  ·  Esc 取消")
                        .w_fill()
                        .truncate()
                        .text_size(12)
                        .text_color(t.sub.mix(footer, 0.25));
                } else {
                    ui.text(&self.error)
                        .text_size(12)
                        .text_color(t.accent)
                        .w_fill()
                        .truncate();
                }
                if button(ui, t, "取消 (Esc)", t.panel, t.ink, false) {
                    self.result = Some(None)
                }
                ok = button(
                    ui,
                    t,
                    action,
                    rgb(brand::BRAND),
                    rgb(brand::ON_BRAND),
                    false,
                );
            });
        let editing = addr.focused() || filter.focused() || name.focused();
        if self.result.is_some() {
            return;
        }
        if addr.submitted() || (enter && addr.focused()) {
            self.submit(true, true);
            ui.clear_focus();
        } else if ok || name.submitted() || (enter && name.focused()) {
            self.submit(false, false);
        } else if filter.submitted() || (enter && filter.focused()) {
            ui.clear_focus();
            self.step(false);
        } else if !editing {
            if ui.take_key(Key::Up) {
                self.step(true)
            }
            if ui.take_key(Key::Down) {
                self.step(false)
            }
            if ui.take_key(Key::Backspace) {
                self.up()
            }
            if ui.take_key(Key::Enter) {
                self.submit(false, self.selected.is_some())
            }
        }
        if self.overwrite.is_some() {
            ui.clear_focus();
        }
        if enter || ok || self.reveal || self.overwrite.is_some() {
            ui.request_repaint();
        }
    }
    fn sidebar(&mut self, ui: &mut Ui, t: Theme) {
        let mut navigate = None;

        let muted = if t.dark { t.sub } else { rgb(0x565e74) };
        let current_volume = self
            .places
            .iter()
            .filter(|(n, p, _)| matches!(*n, "磁盘" | "根目录") && self.dir.starts_with(p))
            .map(|(_, p, _)| p)
            .max_by_key(|p| p.as_os_str().len());
        ui.scroll()
            .style(Style::column().w(220).h_fill().px(10).py(12).bg(t.bg))
            .children(|ui| {
                let mut disks = false;
                let mut extras = false;

                ui.container(row(22.).pb(6).px(8)).children(|ui| {
                    ui.text("常用位置")
                        .text_size(12)
                        .text_color(t.sub.mix(t.bg, 0.2));
                });
                for (label, path, volume) in &self.places {
                    let disk = matches!(*label, "磁盘" | "根目录");
                    if disk && !disks {
                        disks = true;
                        ui.container(row(46.).pt(24).pb(6).px(8)).children(|ui| {
                            ui.text("此电脑 / 磁盘")
                                .text_size(12)
                                .text_color(t.sub.mix(t.bg, 0.2));
                        });
                    }
                    if disks && !disk && !extras {
                        // Keep shortcuts below the last volume out of the bottom gutter.
                        ui.column().h(12).children(|_| {});
                        extras = true;
                    }
                    let active = if disk {
                        current_volume == Some(path)
                    } else {
                        path == &self.dir
                    };
                    let color = if active { t.accent } else { t.ink };
                    let (icon, title) = match *label {
                        "桌面" => (&DESKTOP_WINDOWS, "桌面 (Desktop)"),
                        "下载" => (&DOWNLOAD, "下载 (Downloads)"),
                        "文档" => (&DESCRIPTION, "文档 (Documents)"),
                        "图片" => (&IMAGE, "图片 (Pictures)"),
                        "录屏" => (&VIDEOCAM, "录屏 (Records)"),
                        "视频" => (&VIDEOCAM, "视频 (Videos)"),
                        "磁盘" => (&HARD_DRIVE, *label),
                        _ => (&FOLDER_OPEN, *label),
                    };
                    let used = volume.as_ref().and_then(|v| v.used);
                    let h = if !disk {
                        34
                    } else if active {
                        38
                    } else {
                        36
                    };
                    let mut style = Style::column()
                        .w_fill()
                        .h(h)
                        .px(if active { 9 } else { 8 })
                        .gap(4)
                        .justify_center()
                        .rounded(8)
                        .overflow_hidden()
                        .bg(t.bg);
                    if active {
                        style = style.bg(t.selected).border(
                            1,
                            if t.dark {
                                t.panel.mix(rgb(brand::BRAND), 0.5)
                            } else {
                                rgb(0xffb7d6)
                            },
                        );
                    }
                    let r = ui
                        .container(style)
                        .hover(|s| {
                            if active {
                                s
                            } else {
                                s.bg(t.line.mix(t.bg, 0.7))
                            }
                        })
                        .children_with_response(|ui| {
                            ui.container(row(if disk { 16. } else { 20. }).gap(if disk {
                                8
                            } else {
                                10
                            }))
                            .children(|ui| {
                                let size = if disk { 16. } else { 17. };
                                draw_icon(
                                    ui,
                                    icon,
                                    size,
                                    size,
                                    if active { t.accent } else { t.sub },
                                );
                                let name = if *label == "磁盘" {
                                    let volume_name = volume
                                        .as_ref()
                                        .map(|v| v.name.trim())
                                        .filter(|n| !n.is_empty())
                                        .unwrap_or("本地磁盘");
                                    format!(
                                        "{volume_name} ({})",
                                        path.display().to_string().trim_end_matches(['/', '\\'])
                                    )
                                } else {
                                    title.to_owned()
                                };
                                ui.text(name)
                                    .w_fill()
                                    .text_size(if disk { 12 } else { 13 })
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(color)
                                    .truncate();
                                if let Some(v) = used {
                                    ui.text(format!("{:.0}%", v * 100.))
                                        .font(LABEL)
                                        .text_size(11)
                                        .text_color(if active { t.accent } else { t.sub });
                                }
                            });
                            if let Some(used) = used {
                                let track = if t.dark {
                                    t.line.mix(t.bg, 0.6)
                                } else if active {
                                    rgb(0xffd9e5)
                                } else {
                                    rgb(0xe0e3e5)
                                };
                                ui.container(Style::row().w_fill().h(4).rounded(2).bg(track))
                                    .children(|ui| {
                                        ui.container(
                                            Style::row()
                                                .size(
                                                    if active { 182. } else { 184. }
                                                        * used.clamp(0., 1.),
                                                    4,
                                                )
                                                .rounded(2)
                                                .bg(if active {
                                                    rgb(brand::BRAND)
                                                } else if t.dark {
                                                    muted.mix(track, 0.5)
                                                } else {
                                                    muted
                                                }),
                                        )
                                        .children(|_| {});
                                    });
                            }
                        })
                        .1;
                    if r.clicked() {
                        navigate = Some(path.clone());
                    }
                    ui.column().h(if disk { 4 } else { 2 }).children(|_| {});
                }
            });
        if let Some(path) = navigate {
            self.navigate(path);
            ui.clear_focus();
            ui.request_repaint();
        }
    }
    fn files(&mut self, ui: &mut Ui, t: Theme) {
        ui.column().fill().children(|ui| {
            let (date, kind_width, size) = if ui.window_size().0 < 850. {
                (128, 74, 62)
            } else {
                (140, 96, 72)
            };
            ui.container(row(31.).pb(1).px(16).gap(0)).children(|ui| {
                ui.text("名称")
                    .text_size(12)
                    .text_color(t.sub.mix(t.panel, 0.2))
                    .w_fill();
                ui.text("修改日期")
                    .text_size(12)
                    .text_color(t.sub.mix(t.panel, 0.2))
                    .w(date);
                ui.text("类型")
                    .text_size(12)
                    .text_color(t.sub.mix(t.panel, 0.2))
                    .w(kind_width);
                ui.text("大小")
                    .text_size(12)
                    .text_color(t.sub.mix(t.panel, 0.2))
                    .w(size)
                    .text_align(Align::End);
            });
            rule(ui, if t.dark { t.line } else { rgb(0xeceeef) });
            if self.visible.is_empty() {
                ui.container(centered().fill()).children(|ui| {
                    ui.text(if self.pending.is_some() {
                        "正在读取…"
                    } else if !self.filter.is_empty() {
                        "没有匹配项"
                    } else {
                        "此文件夹为空"
                    })
                    .text_size(13)
                    .text_color(t.sub);
                });
                self.reveal = false;
                return;
            }
            ui.column().h(4).children(|_| {});
            let mut open = false;
            let list = ui
                .list(self.visible.len())
                .row_height(42)
                .fill()
                .show(|ui, i| {
                    let e = &self.entries[self.visible[i]];
                    let on = self.selected == Some(i);

                    let ext = e.path.extension().and_then(|v| v.to_str()).unwrap_or("");
                    let (icon, kind, color) = match ext.to_ascii_lowercase().as_str() {
                        _ if e.dir => (&FOLDER, "文件夹", rgb(0x565e74)),
                        "png" => (&IMAGE, "PNG 图像", t.accent),
                        "jpg" | "jpeg" => (&IMAGE, "JPEG 图像", t.accent),
                        "mp4" => (&MOVIE, "MP4 视频", t.sub),
                        "docx" | "doc" => (&DESCRIPTION, "Word 文档", t.sub),
                        "json" => (&DATA_OBJECT, "JSON 配置", t.sub),
                        "" => (&DESCRIPTION, "文件", t.sub),
                        _ => (&DESCRIPTION, ext, t.sub),
                    };
                    let r = ui.container(Style::column().fill().px(8)).children(|ui| {
                        ui.container(
                            row(40.)
                                .pb(1)
                                .px(10)
                                .gap(0)
                                .rounded(8)
                                .overflow_hidden()
                                .bg(if on { t.selected } else { t.panel }),
                        )
                        .hover(|s| s.bg(if on { t.selected } else { t.bg }))
                        .children_with_response(|ui| {
                            if on {
                                ui.container(
                                    Style::column()
                                        .absolute()
                                        .left(0)
                                        .top(0)
                                        .size(3, 40)
                                        .bg(rgb(brand::BRAND)),
                                )
                                .children(|_| {});
                            }
                            ui.container(
                                Style::row()
                                    .fill()
                                    .items_center()
                                    .pl(if on { 3 } else { 0 })
                                    .gap(10)
                                    .pr(8),
                            )
                            .children(|ui| {
                                draw_icon(
                                    ui,
                                    icon,
                                    18.,
                                    18.,
                                    if t.dark {
                                        if e.dir || on { t.accent } else { t.sub }
                                    } else {
                                        color
                                    },
                                );
                                ui.text(&e.name)
                                    .letter_spacing(if on { 0.12 } else { 0. })
                                    .line_height(20)
                                    .text_size(14)
                                    .text_color(t.ink)
                                    .font_weight(if on {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .truncate();
                                if on {
                                    ui.container(
                                        centered().h(18).min_w(34).px(6).rounded(9).bg(if t.dark {
                                            t.bg
                                        } else {
                                            rgb(0xffcde3)
                                        }),
                                    )
                                    .children(|ui| {
                                        ui.text("已选").text_size(11).text_color(t.accent);
                                    });
                                }
                            });
                            ui.text(&e.modified)
                                .text_size(12)
                                .text_color(t.sub)
                                .w(date)
                                .truncate();
                            ui.text(kind)
                                .text_size(12)
                                .text_color(if on { t.accent } else { t.sub })
                                .w(kind_width)
                                .truncate();
                            ui.text(&e.size)
                                .text_size(12)
                                .text_color(t.sub)
                                .w(size)
                                .text_align(Align::End)
                                .truncate();
                        })
                        .1
                    });
                    if r.clicked() || r.double_clicked() {
                        self.select(i);
                        ui.clear_focus();
                        ui.request_repaint();
                    }
                    if r.double_clicked() {
                        open = true;
                    }
                });
            if self.reveal {
                ui.scroll_to_row(&list, self.selected.unwrap_or(0));
                self.reveal = false;
            }
            if open {
                self.submit(false, true);
            }
        });
    }
    fn confirm(&mut self, ui: &mut Ui, t: Theme, path: &Path) {
        if ui.take_key(Key::Tab) {
            self.replace = !self.replace;
        }
        if ui.take_key(Key::Left) {
            self.replace = false
        }
        if ui.take_key(Key::Right) {
            self.replace = true
        }
        let mut cancel = ui.take_key(Key::Escape);
        let enter = ui.take_key(Key::Enter);
        let mut yes = false;
        ui.container(
            Style::column()
                .w(380)
                .p(20)
                .gap(16)
                .rounded(12)
                .bg(t.panel)
                .border(1, t.line),
        )
        .children(|ui| {
            ui.container(row(36.)).children(|ui| {
                mark(ui, true, t.dark);
                ui.text("文件已存在，是否覆盖？")
                    .text_color(t.ink)
                    .text_size(16);
            });
            ui.scroll()
                .style(
                    Style::column()
                        .w_fill()
                        .h(78)
                        .p(8)
                        .rounded(6)
                        .bg(rgb(0xfffbeb))
                        .border(1, rgb(0xfde68a)),
                )
                .children(|ui| {
                    ui.text(path.display())
                        .text_size(13)
                        .text_color(rgb(0x92400e))
                        .w_fill();
                });
            ui.container(row(36.)).children(|ui| {
                ui.column().w_fill().children(|_| {});
                cancel |= button(ui, t, "取消  Esc", t.panel, t.ink, !self.replace);
                yes = button(
                    ui,
                    t,
                    "确认覆盖",
                    rgb(0xd97706),
                    rgb(0xffffff),
                    self.replace,
                );
            });
        });
        if cancel || enter || yes {
            self.decide(!cancel && (yes || self.replace));
            ui.request_repaint();
        }
    }
}

#[cfg(feature = "screen-tools")]
pub fn run_dialog() -> io::Result<()> {
    possu_platform::popup::serve(|request| show_dialog(request, false))
}

#[cfg(feature = "screen-tools")]
pub fn install_error(message: String) {
    let _ = show_dialog(possu_platform::popup::Request::Error(message), true);
}

#[cfg(feature = "screen-tools")]
fn show_dialog(
    req: possu_platform::popup::Request,
    fallback: bool,
) -> io::Result<Option<possu_platform::popup::Destination>> {
    use super::super::{host, settings};
    use possu_platform::popup::{Destination, Request};
    struct Dialog {
        picker: Option<Picker>,
        warning: bool,
        message: String,
        theme: usize,
        tx: mpsc::Sender<Selection>,
    }
    impl cpui::App for Dialog {
        fn ui(&mut self, ui: &mut Ui) {
            let dark = match self.theme {
                1 => true,
                2 => ui.theme().is_dark(),
                _ => false,
            };
            if let Some(p) = &mut self.picker {
                if let Some(m) = ui.window_monitor() {
                    let a = m.work_area;
                    let (w, h) = size_for(Some((a.w, a.h)));
                    let (cw, ch) = ui.window_size();
                    if (cw - w).abs() > 1. || (ch - h).abs() > 1. {
                        ui.set_window_size(w, h);
                        ui.set_window_position(a.x + (a.w - w) / 2., a.y + (a.h - h) / 2.);
                    }
                }
                p.ui(ui, dark);
                if let Some(choice) = p.take_result() {
                    if let Some(dest) = choice {
                        let _ = self.tx.send(dest);
                    }
                    ui.quit();
                }
                return;
            }
            let t = Theme::new(dark);
            ui.with_theme(native_theme(dark), |ui| {
                ui.container(
                    Style::column()
                        .fill()
                        .p(20)
                        .gap(12)
                        .rounded(12)
                        .bg(t.panel)
                        .border(1, t.line),
                )
                .children(|ui| {
                    fixed_title_bar(ui, row(36.)).children_with_response(|ui| {
                        mark(ui, self.warning, t.dark);
                        ui.text(if self.warning {
                            "操作提醒"
                        } else {
                            "操作失败"
                        })
                        .text_color(t.ink)
                        .text_size(16);
                    });
                    ui.scroll().fill().children(|ui| {
                        ui.text(&self.message)
                            .text_size(13)
                            .text_color(t.sub)
                            .w_fill();
                    });
                    ui.container(row(36.)).children(|ui| {
                        ui.column().w_fill().children(|_| {});
                        if button(
                            ui,
                            t,
                            "知道了  Enter",
                            rgb(brand::BRAND),
                            rgb(brand::ON_BRAND),
                            false,
                        ) || ui.take_key(Key::Escape)
                            || ui.take_key(Key::Enter)
                        {
                            ui.quit();
                        }
                    });
                });
            });
        }
    }
    let warning = matches!(req, Request::Warning(_));
    let (picker, message) = match req {
        Request::Png => (Some(Picker::new(Mode::Save("png"))), String::new()),
        Request::Mp4 => (Some(Picker::new(Mode::Save("mp4"))), String::new()),
        Request::Warning(s) | Request::Error(s) => (None, s),
    };
    #[cfg(feature = "visual-test")]
    let picker = picker.map(|mut p| {
        if let Some(root) = std::env::var_os("POSSU_DIALOG_FIXTURE") {
            match std::env::var("POSSU_SCREEN").as_deref() {
                Ok("open") => p.mode = Mode::Open,
                Ok("folder") => p.mode = Mode::Folder,
                _ => p.name = "Possu.png".into(),
            }
            p.load(root.into());
        }
        p
    });
    let (w, h) = if picker.is_some() { SIZE } else { (360., 200.) };
    let (tx, rx) = mpsc::channel();
    let app = Dialog {
        picker,
        warning,
        message,
        theme: if fallback {
            2
        } else {
            settings::Preferences::load().theme
        },
        tx,
    };
    let options = cpui::Options::new("Possu")
        .size(w, h)
        .centered()
        .always_on_top(true)
        .decorations(false)
        .resizable(false);
    let options = if fallback {
        options
    } else {
        options
            .icon(super::super::integration::icon())
            .fonts(host::fonts())
    };
    cpui::run(options, app).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(rx
        .try_recv()
        .ok()
        .map(|(path, replace)| Destination { path, replace }))
}
