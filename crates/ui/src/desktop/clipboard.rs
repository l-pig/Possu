#![forbid(unsafe_code)]
use super::*;
use super::{icons::*, ui::*};

use possu_platform::clipboard::{self, Item, paste};
#[derive(Default)]
pub(super) struct State {
    pub active: bool,
    epoch: u64,
    items: Vec<Item>,
    pub(super) pinned: std::collections::HashSet<String>,
    visible: Vec<usize>,
    revision: u64,
    selected: usize,
    pub(super) target: clipboard::PasteTarget,
    hint: &'static str,
    confirm: bool,
}
impl State {
    pub(super) fn cancel_confirmation(&mut self) {
        self.confirm = false;
    }
    pub(super) fn reveal_selection(&self, tx: &mut Tx) {
        if !self.visible.is_empty() {
            tx.scroll_into_view(format!("clip-{}", self.selected));
        }
    }
}
const COMMANDS: [&str; 3] = ["锁定屏幕 (Lock Screen)", "切换深色/浅色模式", "清空回收站"];
impl State {
    pub(super) fn motion_state(&self) -> ((u64, usize), usize) {
        ((self.revision, self.visible.len()), self.selected)
    }
    pub fn filter(&mut self, q: &str) {
        // Filtering and pinning can replace the item at an unchanged row index.
        self.revision = self.revision.wrapping_add(1);
        let q = q.trim().to_lowercase();
        self.visible = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| q.is_empty() || item.body.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        self.visible
            .sort_by_key(|&i| !self.pinned.contains(&self.items[i].id));
        self.visible.extend(
            COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, name)| name.to_lowercase().contains(&q))
                .map(|(i, _)| i + self.items.len()),
        );
        self.selected = 0;
        self.confirm = false;
    }
    pub(super) fn current(&self) -> Option<usize> {
        self.visible.get(self.selected).copied()
    }
}

impl Launcher {
    pub(super) fn clear_clips(&mut self) {
        if !self.clips.active {
            return;
        }
        self.clips.active = false;
        self.clips.epoch += 1;
        self.clips.items.clear();
        self.clips.visible.clear();
        self.clips.confirm = false;
        self.query.clear();
        self.search();
    }
    pub(super) fn open_clips(&mut self, tx: &mut Tx) {
        self.hide_epoch = self.hide_epoch.wrapping_add(1);
        self.clips.target = clipboard::paste_target();
        self.settings = None;
        self.cancel_recording();
        self.preview = false;
        self.clips.active = true;
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            self.clips.fixture();
            self.sync_size(tx);
            return;
        }
        self.query.clear();
        self.clips.items.clear();
        self.clips.visible.clear();
        self.clips.selected = 0;
        self.clips.confirm = false;
        self.clips.hint = "正在读取 Windows 剪贴板历史…";
        self.clips.epoch += 1;
        let epoch = self.clips.epoch;
        self.handle.show();

        self.sync_size(tx);
        tx.focus("search", false);
        let handle = self.handle.clone();
        thread::spawn(move || {
            let result = clipboard::history();
            handle.update(move |s, _| {
                if !s.clips.active || s.clips.epoch != epoch {
                    return;
                }
                s.clips.hint = match result {
                    Ok(Some(items)) => {
                        s.clips.items = items;
                        if s.clips.items.is_empty() {
                            "暂无文本记录，可用 Win + V 检查历史设置"
                        } else {
                            ""
                        }
                    }
                    Ok(None) => "剪贴板历史已关闭，请按 Win + V 开启",
                    Err(e) if e.code().0 == 0x80070005u32 as i32 => {
                        "Windows 拒绝访问剪贴板历史，请按 Win + V 查看"
                    }
                    Err(_) => "读取剪贴板历史失败，请重新打开面板重试",
                };
                s.clips.filter(&s.query.text);
            });
        });
    }
    fn pin_clip(&mut self) {
        if let Some(i) = self.clips.current()
            && let Some(item) = self.clips.items.get(i)
        {
            if !self.clips.pinned.remove(&item.id) {
                self.clips.pinned.insert(item.id.clone());
            }
            self.clips.filter(&self.query.text);
            self.clips.selected = self.clips.visible.iter().position(|&v| v == i).unwrap_or(0);
        }
    }
    pub(super) fn clip_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let n = self.clips.visible.len();
        match event.key {
            Key::Escape if self.clips.confirm => self.clips.confirm = false,
            Key::Escape => self.dismiss(tx),
            Key::Up if n > 0 => self.clips.selected = (self.clips.selected + n - 1) % n,
            Key::Down if n > 0 => self.clips.selected = (self.clips.selected + 1) % n,
            Key::Tab => {
                self.clips.selected = if self
                    .clips
                    .current()
                    .is_some_and(|i| i < self.clips.items.len())
                {
                    self.clips
                        .visible
                        .iter()
                        .position(|&i| i >= self.clips.items.len())
                        .unwrap_or(0)
                } else {
                    0
                }
            }
            _ if system::chord(event).as_deref() == Some("Ctrl+C") => self.clip_action(tx, true),
            _ if system::chord(event).as_deref() == Some("Ctrl+P") => self.pin_clip(),
            _ => return false,
        }
        self.clips.confirm = false;
        self.clips.reveal_selection(tx);
        true
    }
    pub(super) fn clip_action(&mut self, tx: &mut Tx, copy: bool) {
        let Some(i) = self.clips.current() else {
            return;
        };
        if let Some(item) = self.clips.items.get(i) {
            let target = self.clips.target;
            let epoch = self.clips.epoch;
            tx.copy_then(item.body.clone(), move |s: &mut Launcher, result, tx| {
                if s.clips.epoch != epoch {
                    return;
                }
                if result.is_err() {
                    s.clips.hint = "复制失败"
                } else if copy || target.is_empty() {
                    s.clips.hint = "已复制到剪贴板"
                } else {
                    s.dismiss(tx);
                    paste(target);
                }
            });
            return;
        }
        if copy || crate::visual() {
            return;
        }
        match i - self.clips.items.len() {
            0 if !self.clips.confirm => self.clips.confirm = true,
            0 => {
                self.clips.confirm = false;
                if possu_platform::shell::lock_workstation() {
                    self.dismiss(tx)
                } else {
                    self.clips.hint = "无法锁定屏幕"
                }
            }
            1 => {
                self.prefs.theme = if self.prefs.theme == 1 { 0 } else { 1 };
                self.save_settings(false);
                self.clips.hint = "已切换 Possu 主题"
            }
            2 if !self.clips.confirm => self.clips.confirm = true,
            2 => {
                self.clips.confirm = false;
                // Keep the native confirmation and progress dialogs enabled.
                self.clips.hint = if possu_platform::shell::empty_recycle_bin() {
                    "回收站操作完成"
                } else {
                    "操作取消或未完成"
                };
            }
            _ => {}
        }
    }
}
fn kind(v: &str) -> (&'static super::Icon, &'static str) {
    if v.starts_with("http://") || v.starts_with("https://") {
        (&LINK, "链接")
    } else if v.starts_with('#') && v.len() == 7 {
        (&PALETTE, "色值")
    } else if v.contains('\n') || v.contains(" --") {
        (&TERMINAL, "代码片段")
    } else {
        (&DESCRIPTION, "文本片段")
    }
}
pub fn view(s: &Launcher, t: Theme, motion: &motion::Motion) -> El {
    const LIST_WIDTH: f32 = 418.;
    const INSET: f32 = 10.;
    let c = &s.clips;
    let mut list = col()
        .w(LIST_WIDTH)
        .h_full()
        .padding(INSET)
        .gap(4.)
        .fill(t.bg)
        .scroll();
    let mut last = None;
    if !c.hint.is_empty() {
        list = list.child(t.small(c.hint));
    }
    for (pos, &i) in c.visible.iter().enumerate() {
        let entry = c.items.get(i);
        let is_clip = entry.is_some();
        if last != Some(is_clip) {
            let count = c
                .visible
                .iter()
                .filter(|&&j| (j < c.items.len()) == is_clip)
                .count();
            list = list.child(
                row()
                    .w_full()
                    .h(28.)
                    .center_y()
                    .child(t.small(if is_clip {
                        "最近剪贴板记录"
                    } else {
                        "快捷系统命令"
                    }))
                    .child(spacer())
                    .child(t.small(format!("{count} 项"))),
            );
            last = Some(is_clip);
        }
        let anim = motion.row(pos);
        let height = if is_clip { 52. } else { 42. };
        let mut item = row()
            .h(height)
            .key(format!("clip-{pos}"))
            .center_y()
            .px(12.)
            .gap(10.)
            .radius(7.)
            .fill(t.selected.alpha(t.selected.a * anim.fill))
            .border(1., rgb(brand::BRAND).alpha(0.35 * anim.fill))
            .hover(t.selected);
        if let Some(v) = entry {
            let mut symbol = icon(kind(&v.body).0, 17.).color(t.accent);
            if let Some(code) = v.body.strip_prefix('#')
                && code.len() == 6
                && let Ok(color) = u32::from_str_radix(code, 16)
            {
                symbol = el().size(16., 16.).radius(4.).fill(rgb(color));
            }
            item = item.child(anim.icon(symbol, 17.)).child(
                col()
                    .grow(1.)
                    .gap(4.)
                    .child(
                        t.body(
                            v.body
                                .lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(90)
                                .collect::<String>(),
                        ),
                    )
                    .child(t.small(format!("{} · {}", v.time, v.source))),
            );
            if c.pinned.contains(&v.id) {
                item = item.child(icon(&KEEP, 15.).color(t.accent));
            }
        } else {
            let n = i - c.items.len();
            item = item
                .child(anim.icon(
                    icon([&LOCK, &CONTRAST, &DELETE_SWEEP][n], 17.).color(t.ink),
                    17.,
                ))
                .child(t.body(COMMANDS[n]))
                .child(spacer())
                .child(t.small(if n == 1 { "外观" } else { "系统" }));
        }
        if c.selected == pos {
            item = item.child(anim.hint(t.small("↵")));
        }
        let item = item.on_press(move |s: &mut Launcher, tx: &mut Tx| {
            s.clips.selected = pos;
            s.clips.confirm = false;
            tx.focus("search", false);
        });
        list = list.child(anim.frame(item, LIST_WIDTH - 2. * INSET, height, 1., 0.));
    }
    let mut pane = col()
        .key(format!("clipboard-detail-{:?}", c.current()))
        .w(299.)
        .h_full()
        .padding(16.)
        .gap(12.);
    if let Some(i) = c.current() {
        if let Some(v) = c.items.get(i) {
            pane = pane
                .child(label(kind(&v.body).1, 13., 600., t.accent))
                .child(
                    col()
                        .h(110.)
                        .w_full()
                        .padding(10.)
                        .radius(7.)
                        .fill(t.bg)
                        .border(1., t.line)
                        .scroll()
                        .child(
                            text(v.body.chars().take(4096).collect::<String>())
                                .font(TextStyle::new(14., 400.))
                                .color(t.ink)
                                .wrap_anywhere(),
                        ),
                )
                .child(
                    row()
                        .gap(12.)
                        .child(
                            col()
                                .w(122.)
                                .padding(9.)
                                .fill(t.bg)
                                .radius(6.)
                                .child(t.small("字符数"))
                                .child(t.body(format!("{} 个字符", v.body.chars().count()))),
                        )
                        .child(
                            col()
                                .w(130.)
                                .padding(9.)
                                .fill(t.bg)
                                .radius(6.)
                                .child(t.small("来源应用"))
                                .child(t.body(&v.source)),
                        ),
                )
                .child(spacer())
                .child(t.rule());
            for (n, (name, key)) in [
                (
                    if c.target.is_empty() {
                        "复制到剪贴板"
                    } else {
                        "粘贴到当前窗口"
                    },
                    "Enter",
                ),
                ("仅复制", "Ctrl+C"),
                (
                    if c.pinned.contains(&v.id) {
                        "取消固定"
                    } else {
                        "固定"
                    },
                    "Ctrl+P",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                pane = pane.child(
                    row()
                        .w_full()
                        .h(26.)
                        .center_y()
                        .hover(t.selected)
                        .child(t.body(name))
                        .child(spacer())
                        .child(t.key(key))
                        .on_press(move |s: &mut Launcher, tx: &mut Tx| {
                            if n == 2 {
                                s.pin_clip()
                            } else {
                                s.clip_action(tx, n == 1)
                            }
                        }),
                );
            }
        } else {
            pane = pane
                .child(t.body(COMMANDS[i - c.items.len()]))
                .child(t.small(if c.confirm {
                    if i == c.items.len() {
                        "再次确认将锁定 Windows"
                    } else {
                        "再次确认将打开系统清空对话框"
                    }
                } else {
                    "快捷命令"
                }))
                .child(t.button(
                    if c.confirm {
                        "确认继续"
                    } else {
                        "执行  Enter"
                    },
                    |s, tx| s.clip_action(tx, false),
                ));
        }
    } else {
        pane = pane.child(t.small("没有匹配的记录或命令"));
    }
    col()
        .w_full()
        .grow(1.)
        .child(
            row()
                .w_full()
                .grow(1.)
                .child(list)
                .child(el().w(1.).h_full().fill(t.line))
                .child(pane),
        )
        .child(t.rule())
        .child(
            row()
                .w_full()
                .h(38.)
                .center_y()
                .px(14.)
                .gap(14.)
                .child(t.hint("↑↓", "选择"))
                .child(t.hint("Tab", "切换命令模式"))
                .child(spacer())
                .child(t.hint("Esc", "关闭").on_press(Launcher::dismiss)),
        )
}
#[cfg(feature = "visual-test")]
impl State {
    pub fn simulate_confirmation(&mut self) {
        self.selected = self.items.len();
        self.confirm = true;
    }
    pub fn assert_unconfirmed(&self) {
        assert!(!self.confirm);
    }
    pub fn fixture(&mut self) {
        self.active = true;
        self.items = [
            "https://example.org/possu/index",
            "npm run build -- --mode production",
            "#FF7EB6",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, body)| Item {
            id: i.to_string(),
            body: body.into(),
            source: ["Chrome", "VS Code", "Figma"][i].into(),
            time: "今天 14:32".into(),
        })
        .collect();
        self.filter("");
    }
}
