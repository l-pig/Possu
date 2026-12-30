use super::*;
use possu_plugins::{Output, Transform};
use ui::{Theme, label, rgb};

// Stitch T119. Keep the icon tied to the command when filtering or loading extensions.
pub(super) fn tool_icon(id: &str) -> &'static Icon {
    match id {
        "possu.text.camel" => &Icon {
            name: "camel",
            path: IconPath::Outline18(&[IconStroke {
                data: "M2 13C3.5 13 4.2 6.5 6 6.5C7.8 6.5 8 11.5 9.5 11.5C11 11.5 11.4 5 13.2 5C15 5 15.2 13 16.5 13",
                width: 1.75,
                offset: (0.0, 0.0),
            }]),
        },
        "possu.text.snake" => &Icon {
            name: "snake",
            path: IconPath::Outline18(&[
                IconStroke {
                    data: "M12.5 4.5C12.5 3.4 11.1 2.75 9.2 2.75C7.1 2.75 5.8 3.6 5.8 4.9C5.8 6.4 7.5 6.8 9.2 7.2C11.1 7.6 12.6 8.1 12.6 9.6C12.6 11 11.1 11.8 9 11.8C7 11.8 5.6 11 5.5 9.9",
                    width: 1.65,
                    offset: (0.0, 0.0),
                },
                IconStroke {
                    data: "M4 14.75H14",
                    width: 1.75,
                    offset: (0.0, 0.0),
                },
            ]),
        },
        "possu.text.base64" => &Icon {
            name: "base64",
            path: IconPath::Outline18(&[
                IconStroke {
                    data: "M4.95 3.5H13.05A2.2 2.2 0 0 1 15.25 5.7V12.3A2.2 2.2 0 0 1 13.05 14.5H4.95A2.2 2.2 0 0 1 2.75 12.3V5.7A2.2 2.2 0 0 1 4.95 3.5Z",
                    width: 1.6,
                    offset: (0.0, 0.0),
                },
                IconStroke {
                    data: "M6.25 7.4H11.75M6.25 10.6H11.75",
                    width: 1.65,
                    offset: (0.0, 0.0),
                },
            ]),
        },
        "possu.text.url" | "possu.text.decode" => &Icon {
            name: "url",
            path: IconPath::Outline18(&[
                IconStroke {
                    data: "M7.6 10.4L10.4 7.6",
                    width: 1.65,
                    offset: (0.0, 0.0),
                },
                IconStroke {
                    data: "M6.8 12.6L5.5 13.9C4.4 15 2.6 15 1.5 13.9C0.4 12.8 0.4 11 1.5 9.9L3.6 7.8C4.7 6.7 6.5 6.7 7.6 7.8",
                    width: 1.6,
                    offset: (1.5, -0.8),
                },
                IconStroke {
                    data: "M11.2 5.4L12.5 4.1C13.6 3 15.4 3 16.5 4.1C17.6 5.2 17.6 7 16.5 8.1L14.4 10.2C13.3 11.3 11.5 11.3 10.4 10.2",
                    width: 1.6,
                    offset: (-1.5, 0.8),
                },
            ]),
        },
        "possu.text.sha256" => &Icon {
            name: "sha256",
            path: IconPath::Outline18(&[
                IconStroke {
                    data: "M9 2.4L14.5 4.6V8.7C14.5 12.1 12.15 14.95 9 15.8C5.85 14.95 3.5 12.1 3.5 8.7V4.6L9 2.4Z",
                    width: 1.6,
                    offset: (0.0, 0.0),
                },
                IconStroke {
                    data: "M6.8 9.1L8.3 10.6L11.4 7.5",
                    width: 1.6,
                    offset: (0.0, 0.0),
                },
            ]),
        },
        "possu.text.timestamp" => &Icon {
            name: "timestamp",
            path: IconPath::Outline18(&[
                IconStroke {
                    data: "M9 2.5C12.5899 2.5 15.5 5.41015 15.5 9C15.5 12.5899 12.5899 15.5 9 15.5C5.41015 15.5 2.5 12.5899 2.5 9C2.5 5.41015 5.41015 2.5 9 2.5Z",
                    width: 1.6,
                    offset: (0., 0.),
                },
                IconStroke {
                    data: "M9 5.5V9L11.5 10.75",
                    width: 1.65,
                    offset: (0., 0.),
                },
            ]),
        },
        "possu.text.json" | "possu.text.compact" => &icons::CODE_BLOCKS,
        "possu.text.date" | "possu.text.cron" => &icons::SCHEDULE,
        "possu.text.path" => &icons::FOLDER_OPEN,
        "possu.text.regex" | "possu.text.qr" => &icons::CODE_BLOCKS,
        "possu.text.b64" => tool_icon("possu.text.base64"),
        "possu.text.radix" | "possu.text.unit" | "possu.text.fx" | "possu.text.calc" => &Icon {
            name: "calculator",
            path: IconPath::Outline18(&[IconStroke {
                data: "M5.25 1.5H12.75Q15 1.5 15 3.75V14.25Q15 16.5 12.75 16.5H5.25Q3 16.5 3 14.25V3.75Q3 1.5 5.25 1.5ZM6 4.5H12V7.5H6ZM6 10.5h.01M9 10.5h.01M12 10.5h.01M6 13.5h.01M9 13.5h.01M12 13.5h.01",
                width: 1.35,
                offset: (0., 0.),
            }]),
        },
        _ => &icons::APPS,
    }
}

pub(super) struct State {
    commands: Vec<Transform>,
    visible: Vec<usize>,
    selected: usize,
    revision: u64,
    copy_millis: bool,
    empty: bool,
    pub(super) result: Result<Output, String>,
    notice: &'static str,
}
impl State {
    #[cfg(feature = "visual-test")]
    pub(super) fn select_timestamp(&mut self, text: &str) {
        self.selected = self
            .visible
            .iter()
            .position(|&i| self.commands[i].id == "possu.text.timestamp")
            .unwrap();
        self.update(text, false);
    }
    pub(super) fn motion_state(&self) -> ((u64, usize), usize) {
        ((self.revision, self.visible.len()), self.selected)
    }

    fn update(&mut self, input: &str, reset: bool) {
        let previous = self.visible.get(self.selected).copied();
        let mut text = input;
        self.visible = (0..self.commands.len()).collect();
        if let Some((prefix, key)) = input.rsplit_once(' ') {
            let matches: Vec<_> = self
                .visible
                .iter()
                .copied()
                .filter(|&i| self.commands[i].matches(key))
                .collect();
            if !matches.is_empty() {
                self.visible = matches;
                text = prefix
            }
        }
        if reset {
            self.revision = self.revision.wrapping_add(1);
            // Keep the selected tool live while the user types or removes an alias.
            self.selected = previous
                .and_then(|id| self.visible.iter().position(|&i| i == id))
                .unwrap_or(0)
        }
        self.notice = "";
        self.empty = text.trim().is_empty();
        self.result = self.commands[self.visible[self.selected]].preview(text);
        if !matches!(self.result, Ok(Output::Unix(_))) {
            self.copy_millis = false;
        }
    }
    fn copy_value(&self) -> Option<&str> {
        match self.result.as_ref().ok()? {
            Output::Unix(time) if self.copy_millis => Some(&time.millis),
            value => Some(value.value()),
        }
    }
}
impl Launcher {
    pub(super) fn open_transform(&mut self, tool: &str, tx: &mut Tx) {
        let input = self.query.text.trim().to_owned();
        self.query = TextEdit::new("tx:");
        self.transform_input();
        self.query = TextEdit::new(&input);
        let state = self.transform.as_mut().unwrap();
        state.selected = state
            .commands
            .iter()
            .position(|c| c.matches(tool))
            .unwrap_or(0);
        state.update(&input, false);
        self.sync_size(tx);
        tx.scroll_into_view(format!("tx-{}", self.transform.as_ref().unwrap().selected));
        tx.focus("search", false);
    }
    pub(super) fn transform_input(&mut self) -> bool {
        if self.transform.is_none() {
            let Some(text) = self
                .query
                .text
                .strip_prefix("tx:")
                .or_else(|| self.query.text.strip_prefix('>'))
            else {
                return false;
            };
            self.query.text = text.to_owned();
            self.seq += 1;
            self.close_preview();
            self.hits.clear();
            let root = (!crate::visual())
                .then(possu_platform::paths::config_dir)
                .flatten()
                .map(|p| p.join("Plugins"));
            self.transform = Some(State {
                commands: possu_plugins::registry(root.as_deref()),
                visible: vec![],
                selected: 0,
                revision: 0,
                copy_millis: false,
                empty: true,
                result: Ok(Output::Text(String::new())),
                notice: "",
            });
        }
        self.transform
            .as_mut()
            .unwrap()
            .update(&self.query.text, true);
        true
    }
    pub(super) fn reset_transform(&mut self) {
        if self.transform.take().is_some() {
            self.query.clear()
        }
    }
    fn exit_transform(&mut self, tx: &mut Tx) {
        self.reset_transform();
        self.clear(tx);
    }
    fn copy_transform(&mut self, tx: &mut Tx, close: bool) {
        let Some(state) = &mut self.transform else {
            return;
        };
        let Some(value) = state.copy_value() else {
            return;
        };
        if value.is_empty() {
            return;
        }
        if tx.copy(value).is_err() {
            state.notice = "复制失败";
            return;
        }
        state.notice = match state.result {
            Ok(Output::Unix(_)) if state.copy_millis => "已复制毫秒",
            Ok(Output::Unix(_)) => "已复制秒",
            _ => "已复制",
        };
        if close {
            self.reset_transform();
            self.dismiss(tx)
        }
    }
    fn choose_transform(&mut self, i: usize, tx: &mut Tx) {
        if let Some(state) = &mut self.transform
            && i < state.visible.len()
        {
            state.selected = i;
            state.update(&self.query.text, false);
            tx.scroll_into_view(format!("tx-{i}"));
            tx.focus("search", false);
        }
    }
    pub(super) fn transform_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let state = self.transform.as_ref().unwrap();
        let n = state.visible.len();
        match event.key {
            Key::Left | Key::Right
                if matches!(state.result, Ok(Output::Unix(_)))
                    && !event.mods.ctrl
                    && !event.mods.alt
                    && !event.mods.shift
                    && !event.mods.cmd
                    && !event.logo =>
            {
                let state = self.transform.as_mut().unwrap();
                state.copy_millis = !state.copy_millis;
                state.notice = "";
            }
            Key::Escape => self.exit_transform(tx),
            Key::Down => self.choose_transform((state.selected + 1) % n, tx),
            Key::Up => self.choose_transform((state.selected + n - 1) % n, tx),
            Key::Enter | Key::Tab => {
                if !tx.key_repeat() {
                    self.copy_transform(tx, event.key == Key::Enter)
                }
            }
            _ => return false,
        }
        true
    }
}
// Stitch T125. The active unit is also used by Enter and Tab.
fn unix_row(t: Theme, value: &str, millis: bool, active: bool) -> El {
    let unit = if millis { "毫秒" } else { "秒" };
    let digits = value.trim_start_matches('-').len();
    let ink = if active { t.accent } else { t.sub };
    let border = if active {
        rgb(brand::BRAND).alpha(0.6)
    } else if t.dark {
        t.line
    } else {
        rgb(0xdac0c7).alpha(0.6)
    };
    let mut heading = row().center_y().gap(8.).child(label(
        format!("Unix {unit}（{digits} 位）"),
        12.,
        500.,
        ink,
    ));
    if active {
        heading = heading.child(
            row()
                .px(6.)
                .h(18.)
                .radius(4.)
                .center()
                .fill(if t.dark {
                    t.panel
                } else {
                    rgb(0xffd9e5).alpha(0.6)
                })
                .child(label(
                    "主目标",
                    11.,
                    500.,
                    if t.dark { t.accent } else { rgb(0x841a51) },
                )),
        );
    }
    row()
        .w_full()
        .padding(12.)
        .radius(8.)
        .center_y()
        .gap(8.)
        .fill(if active { t.selected } else { t.panel })
        .border(1., border)
        .child(
            col()
                .grow(1.)
                .gap(2.)
                .child(heading)
                .child(label(value, 20., 600., t.ink)),
        )
        .child(
            row()
                .key(if millis {
                    "copy-millis"
                } else {
                    "copy-seconds"
                })
                .h(28.)
                .px(10.)
                .center()
                .radius(4.)
                .border(1., border)
                .fill(t.panel)
                .hover(t.selected)
                .child(label("复制", 11., 500., ink))
                .on_press(move |s, tx| {
                    if let Some(state) = &mut s.transform {
                        state.copy_millis = millis;
                        s.copy_transform(tx, false);
                    }
                }),
        )
}

fn timestamp_preview(state: &State, t: Theme) -> El {
    let brand = rgb(brand::BRAND);
    let outline = if t.dark { t.line } else { rgb(0xdac0c7) };
    let badge = |text: &str| {
        row()
            .center()
            .h(24.)
            .px(10.)
            .radius(12.)
            .fill(t.selected)
            .border(1., brand.alpha(0.6))
            .child(label(text, 12., 500., t.accent))
    };
    let mut card = col()
        .w_full()
        .grow(1.)
        .padding(16.)
        .gap(12.)
        .radius(8.)
        .fill(if t.dark { t.panel } else { rgb(0xf2f4f6) })
        .border(1., outline.alpha(0.6));
    let mut close_label = "Enter 复制并关闭".to_owned();
    match &state.result {
        Ok(Output::Unix(time)) => {
            let target = if state.copy_millis {
                &time.millis
            } else {
                &time.seconds
            };
            close_label = format!("Enter 复制并关闭 ({target})");
            card = card
                .child(row().child(badge(&format!("已识别：日期时间 · UTC{}", time.offset))))
                .child(
                    col()
                        .w_full()
                        .gap(8.)
                        .child(unix_row(t, &time.seconds, false, !state.copy_millis))
                        .child(unix_row(t, &time.millis, true, state.copy_millis)),
                )
                .child(el().grow(1.))
                .child(
                    row()
                        .w_full()
                        .child(t.small(state.notice).grow(1.))
                        .child(t.small(format!(
                            "{} · UTC{}",
                            if time.explicit_offset {
                                "指定时区"
                            } else {
                                "本地时间"
                            },
                            time.offset
                        ))),
                );
        }
        Err(_) if state.empty => {
            card = card
                .child(row().child(badge("时间戳 → 日期")))
                .child(t.body("1700000000 或 1700000000123"))
                .child(row().child(badge("日期 → 时间戳")))
                .child(t.body("2023-11-15 06:13:20.123"))
                .child(t.small("未指定时区时按本地时间解析"));
        }
        Ok(Output::Timestamp(time)) => {
            let unit = if time.milliseconds { "毫秒" } else { "秒" };
            card = card
                .child(row().child(badge(&format!("已识别：Unix {unit} ({} 位)", time.digits))))
                .child(label(&time.local, 22., 600., t.ink))
                .child(t.small(format!("本地时间 (UTC{})", time.offset)))
                .child(el().grow(1.))
                .child(
                    row()
                        .w_full()
                        .child(t.small(state.notice).grow(1.))
                        .child(t.small(format!("Unix {unit} · UTC{}", time.offset))),
                );
        }
        Err(message) => card = card.child(t.body(message).w_full().wrap_anywhere()),
        _ => unreachable!(),
    }
    col()
        .grow(1.)
        .h_full()
        .padding(24.)
        .gap(16.)
        .fill(t.bg)
        .child(
            row()
                .w_full()
                .center_y()
                .child(label("实时转换结果", 16., 600., t.ink).grow(1.))
                .child(badge("时间戳转换")),
        )
        .child(card)
        .child(
            row()
                .w_full()
                .gap(8.)
                .child(
                    row()
                        .key("timestamp-close")
                        .grow(1.)
                        .h(38.)
                        .center()
                        .radius(8.)
                        .fill(brand)
                        .hover(rgb(brand::BRAND_HOVER))
                        .child(label(close_label, 14., 600., rgb(0x191c1e)))
                        .on_press(|s, tx| s.copy_transform(tx, true)),
                )
                .child(
                    row()
                        .key("timestamp-copy")
                        .px(16.)
                        .h(38.)
                        .center()
                        .radius(8.)
                        .fill(t.panel)
                        .hover(t.selected)
                        .border(1., outline.alpha(0.8))
                        .child(t.body("Tab 仅复制"))
                        .on_press(|s, tx| s.copy_transform(tx, false)),
                ),
        )
}
pub(super) fn view(s: &Launcher, t: Theme, motion: &mut motion::Motion) -> El {
    let state = s.transform.as_ref().unwrap();
    let header = row()
        .w_full()
        .h(56.)
        .px(16.)
        .center_y()
        .gap(10.)
        .window_drag()
        .child(icon(&icons::SEARCH, 20.).color(t.accent))
        .child(
            row()
                .px(10.)
                .h(28.)
                .center_y()
                .radius(14.)
                .fill(t.selected)
                .child(label("tx: 文本转换", 13., 600., t.accent)),
        )
        .child(ui::field(s, t))
        .child(t.key("Esc").on_press(Launcher::exit_transform));
    let mut list = col().w(320.).h_full().scroll().child(el().h(8.));
    let selected = if t.dark { t.selected } else { rgb(0xfff0f7) };
    for (i, &index) in state.visible.iter().enumerate() {
        let anim = motion.row(i);
        let transient = anim.transient();
        let (ink, bg) = if t.dark {
            (
                rgb(0x94a3b8).mix(rgb(0xff8ec2), anim.zoom),
                rgb(0x1e293b).mix(rgb(0x3e293c), anim.fill),
            )
        } else {
            (
                rgb(0x565e74).mix(rgb(0x841a51), anim.zoom),
                rgb(0xf2f4f6).mix(selected.mix(rgb(0xffd9e5), 0.6), anim.fill),
            )
        };
        let tool = &state.commands[index];
        let tile = el()
            .size(28., 28.)
            .radius(8.)
            .fill(bg)
            .center()
            .child(icon(tool_icon(&tool.id), 18.).color(ink));
        let content = row()
            .h(50.)
            .center_y()
            .gap(12.)
            .child(transient.icon(tile, 28.))
            .child(label(
                &tool.title,
                14.,
                if i == state.selected { 600. } else { 400. },
                t.ink,
            ));
        // Keep the full row clickable and its edge marker outside the scaled content.
        list = list.child(
            row()
                .key(format!("tx-{i}"))
                .w_full()
                .h(50.)
                .px(16.)
                .fill(selected.alpha(selected.a * anim.fill))
                .hover(t.bg)
                .child(
                    el().absolute()
                        .left(0.)
                        .top(0.)
                        .size(3., 50.)
                        .fill(rgb(if t.dark { 0xff7eb6 } else { 0xc81e6a }).alpha(anim.marker)),
                )
                .child(transient.frame(content, 320. - 32., 50., 1., 0.))
                .child(
                    el().absolute()
                        .left(296.)
                        .top(0.)
                        .h(50.)
                        .center_y()
                        .child(anim.hint(label(
                            "›",
                            18.,
                            600.,
                            if t.dark { t.accent } else { rgb(0xc81e6a) },
                        ))),
                )
                .on_press(move |s, tx| s.choose_transform(i, tx)),
        );
    }
    let preview = if state.commands[state.visible[state.selected]].id == "possu.text.timestamp" {
        timestamp_preview(state, t)
    } else {
        let result = state
            .result
            .as_ref()
            .map(Output::value)
            .unwrap_or_else(|e| e);
        col()
            .grow(1.)
            .h_full()
            .fill(t.bg)
            .padding(16.)
            .gap(12.)
            .child(t.body("实时转换结果"))
            .child(label(
                &state.commands[state.visible[state.selected]].title,
                12.,
                600.,
                t.accent,
            ))
            .child(
                col()
                    .w_full()
                    .grow(1.)
                    .scroll()
                    .child(t.body(result).w_full().wrap_anywhere()),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.)
                    .child(t.small(format!("{} 字符", result.chars().count())).grow(1.))
                    .child(t.small(state.notice))
                    .child(t.button("复制", |s, tx| s.copy_transform(tx, false))),
            )
    };
    let mut hints = row()
        .w_full()
        .h(40.)
        .center_y()
        .px(16.)
        .gap(14.)
        .child(t.hint("↑ ↓", "选择"));
    if matches!(state.result, Ok(Output::Unix(_))) {
        hints = hints.child(t.hint("← →", "切换秒/毫秒"));
    }
    let body = col()
        .w_full()
        .grow(1.)
        .child(row().w_full().grow(1.).child(list).child(preview))
        .child(t.rule())
        .child(
            hints
                .child(t.hint("Tab", "复制"))
                .child(t.hint("Enter", "复制并关闭"))
                .child(t.hint("Esc", "退出转换")),
        );
    col()
        .w_full()
        .h_full()
        .child(header)
        .child(t.rule())
        .child(motion.scene(body))
}
