#![forbid(unsafe_code)]
use super::*;
mod media;
mod recycle;
use super::{icons::*, ui::*};

use clipboard::paste;
use possu_platform::clipboard::{self, Content, Item};
#[derive(Default)]
pub(super) struct State {
    pub active: bool,
    epoch: u64,
    items: Vec<Item>,
    history_len: usize,
    qr: std::collections::HashMap<usize, Option<String>>,
    qr_busy: bool,
    favorites: std::collections::HashSet<usize>,
    saved_view: bool,
    save_failed: bool,
    saving: bool,
    previews: Vec<Option<media::Preview>>,
    pub(super) pinned: std::collections::HashSet<String>,
    visible: Vec<usize>,
    revision: u64,
    selected: usize,
    pub(super) target: clipboard::PasteTarget,
    hint: &'static str,
    confirm: bool,
    bin: BinStatus,
    dialog: recycle::Dialog,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum BinStatus {
    #[default]
    Ready,
    Confirming,
    Running,
    Cancelled,
    Done,
    Failed,
}
impl BinStatus {
    fn begin(&mut self) -> bool {
        if matches!(self, Self::Confirming | Self::Running) {
            return false;
        }
        *self = Self::Confirming;
        true
    }

    fn confirmed<F: FnOnce() -> bool>(
        &mut self,
        job: Option<F>,
    ) -> Option<impl FnOnce() -> Self + use<F>> {
        if *self != Self::Confirming {
            return None;
        }
        *self = if job.is_some() {
            Self::Running
        } else {
            Self::Cancelled
        };
        job.map(|run| move || if run() { Self::Done } else { Self::Failed })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Ready => "快捷命令",
            Self::Confirming => "等待确认",
            Self::Running => "正在清空回收站…",
            Self::Cancelled => "已取消清空",
            Self::Done => "已清空回收站",
            Self::Failed => "回收站未能完全清空",
        }
    }
}

#[cfg(test)]
#[test]
fn empty_bin_requires_confirmation_and_blocks_duplicate_jobs() {
    let mut state = BinStatus::default();
    assert!(state.confirmed(Some(|| panic!())).is_none());
    assert!(state.begin());
    assert!(!state.begin());
    assert!(state.confirmed(None::<fn() -> bool>).is_none());
    assert_eq!(state, BinStatus::Cancelled);
    for (ok, expected) in [(true, BinStatus::Done), (false, BinStatus::Failed)] {
        assert!(state.begin());
        let job = state.confirmed(Some(|| ok)).unwrap();
        assert_eq!(state, BinStatus::Running);
        assert!(!state.begin());
        assert!(state.confirmed(Some(|| panic!())).is_none());
        state = job();
        assert_eq!(state, expected);
    }
}

impl State {
    pub(super) fn bin_open(&self) -> bool {
        self.active && self.bin == BinStatus::Confirming
    }
    pub(super) fn cancel_confirmation(&mut self) {
        if self.bin == BinStatus::Confirming {
            self.dialog = Default::default();
            self.bin = BinStatus::Cancelled;
        }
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
        self.visible = clipboard::matching(&self.items, &self.pinned, &q);
        self.visible.retain(|i| {
            if self.saved_view {
                self.favorites.contains(i)
            } else {
                *i < self.history_len
            }
        });
        if !self.saved_view {
            self.visible.extend(
                COMMANDS
                    .iter()
                    .enumerate()
                    .filter(|(i, name)| {
                        (*i == 1
                            || (*i == 0 && possu_platform::shell::lock_job().is_some())
                            || (*i == 2 && possu_platform::shell::recycle_bin_job().is_some()))
                            && name.to_lowercase().contains(&q)
                    })
                    .map(|(i, _)| i + self.items.len()),
            );
        }
        self.selected = 0;
        self.cancel_confirmation();
    }
    pub(super) fn current(&self) -> Option<usize> {
        self.visible.get(self.selected).copied()
    }
}

impl Launcher {
    // Decode only the selected object; a long history must not delay opening.
    pub(super) fn check_clip_qr(&mut self) {
        if !self.clips.active || self.clips.qr_busy || crate::visual() {
            return;
        }
        let Some(i) = self.clips.current() else {
            return;
        };
        if self.clips.qr.contains_key(&i) {
            return;
        }
        let Some(item) = self.clips.items.get(i) else {
            return;
        };
        if matches!(item.content, Content::Text(_)) {
            return;
        }
        let epoch = self.clips.epoch;
        let content = item.content.clone();
        let handle = self.handle.clone();
        self.clips.qr_busy = true;
        thread::spawn(move || {
            let qr = recognition::read_qr(&content);
            handle.update(move |s, _| {
                s.clips.qr_busy = false;
                if s.clips.epoch == epoch && s.clips.active {
                    s.clips.qr.insert(i, qr);
                }
            });
        });
    }
    fn copy_clip_qr(&mut self, tx: &mut Tx) {
        if let Some(i) = self.clips.current()
            && let Some(Some(value)) = self.clips.qr.get(&i)
        {
            self.clips.hint = if tx.copy(value).is_ok() {
                "已复制二维码文本"
            } else {
                "复制失败"
            };
        }
    }
    pub(super) fn clear_clips(&mut self) {
        if !self.clips.active {
            return;
        }
        self.clips.cancel_confirmation();
        self.clips.active = false;
        self.clips.epoch += 1;
        self.clips.items.clear();
        self.clips.qr.clear();
        self.clips.favorites.clear();
        self.clips.history_len = 0;
        self.clips.saved_view = false;
        self.clips.previews.clear();
        self.clips.visible.clear();
        self.clips.confirm = false;
        self.query.clear();
        self.search();
    }
    pub(super) fn open_clips(&mut self, tx: &mut Tx) {
        self.reset_transform();
        self.hide_epoch = self.hide_epoch.wrapping_add(1);
        self.clips.target = clipboard::paste_target();
        self.settings = None;
        self.cancel_recording();
        self.close_preview();
        self.clips.cancel_confirmation();
        self.clips.active = true;
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            self.clips.fixture();
            self.sync_size(tx);
            return;
        }
        self.query.clear();
        self.clips.items.clear();
        self.clips.qr.clear();
        self.clips.favorites.clear();
        self.clips.history_len = 0;
        self.clips.saved_view = false;
        self.clips.previews.clear();
        self.clips.visible.clear();
        self.clips.selected = 0;
        self.clips.confirm = false;
        self.handle.show();
        self.sync_size(tx);
        tx.focus("search", false);
        self.load_clips();
    }
    fn load_clips(&mut self) {
        self.clips.hint = "正在读取当前剪贴板…";
        self.clips.epoch += 1;
        let epoch = self.clips.epoch;
        let handle = self.handle.clone();
        thread::spawn(move || {
            let current = clipboard::history();
            let unavailable = current.is_err();
            let mut items = current.unwrap_or_default();
            let history_len = items.len();
            let saved = possu_platform::paths::config_dir()
                .ok_or(std::io::ErrorKind::NotFound.into())
                .and_then(|d| clipboard::read_favorites(&d));
            let failed = saved.is_err();
            let mut favorites = std::collections::HashSet::new();
            for mut item in saved.unwrap_or_default() {
                let index = items
                    .iter()
                    .position(|v| v.content == item.content)
                    .unwrap_or_else(|| {
                        let next = items.len();
                        item.id = format!("saved-{}", item.id.trim_start_matches("saved-"));
                        items.push(item);
                        next
                    });
                favorites.insert(index);
            }
            let previews = items.iter().map(media::Preview::prepare).collect();
            handle.update(move |s, _| {
                let c = &mut s.clips;
                if !c.active || c.epoch != epoch {
                    return;
                }
                c.pinned
                    .retain(|id| items.iter().any(|item| &item.id == id));
                c.items = items;
                c.previews = previews;
                c.history_len = history_len;
                c.favorites = favorites;
                c.save_failed = failed;
                c.hint = if failed {
                    "收藏读取失败，已暂停写入"
                } else if unavailable {
                    "当前剪贴板暂不可用"
                } else if history_len == 0 && !c.saved_view {
                    "本次会话暂无记录"
                } else {
                    ""
                };
                c.filter(&s.query.text);
            });
        });
    }
    fn switch_clips(&mut self, saved: bool, tx: &mut Tx) {
        self.clips.saved_view = saved;
        self.clips.hint = if self.clips.save_failed {
            "收藏读取失败，已暂停写入"
        } else {
            ""
        };
        self.clips.filter(&self.query.text);
        self.clips.reveal_selection(tx);
        tx.focus("search", false);
    }
    fn toggle_recording(&mut self, tx: &mut Tx) {
        self.prefs.auto_clipboard = !self.prefs.auto_clipboard;
        if !crate::visual() {
            self.save_settings(false);
            if !self.settings_error.is_empty() && self.prefs.auto_clipboard {
                self.prefs.auto_clipboard = false;
                self.clips.hint = "设置保存失败，自动记录未开启";
                return;
            }
            clipboard::set_recording(self.prefs.auto_clipboard);
        }
        self.clips.hint = if !self.settings_error.is_empty() {
            "仅本次暂停，设置保存失败"
        } else if self.prefs.auto_clipboard {
            "后台记录已开启，可能包含密码等敏感内容"
        } else {
            "后台记录已暂停"
        };
        tx.focus("search", false);
    }
    fn favorite_clip(&mut self) {
        let c = &mut self.clips;
        if c.saving || c.save_failed {
            return;
        }
        let Some(i) = c.current().filter(|&i| i < c.items.len()) else {
            return;
        };
        let mut next = c.favorites.clone();
        let add = next.insert(i);
        if !add {
            next.remove(&i);
        }
        let mut entries = vec![];
        let mut bytes = 0;
        for (n, item) in c.items.iter().enumerate() {
            if next.contains(&n) {
                bytes += item.content.bytes();
                if bytes > clipboard::MAX_BYTES || entries.len() >= clipboard::MAX_ITEMS {
                    c.hint = "收藏最多 25 条、合计 64 MiB";
                    return;
                }
                entries.push(item.clone());
            }
        }
        let epoch = c.epoch;
        c.saving = true;
        c.hint = "正在保存…";
        let finish = move |s: &mut Launcher, ok: bool| {
            let c = &mut s.clips;
            c.saving = false;
            if !c.active {
                return;
            }
            if c.epoch != epoch {
                s.load_clips();
                return;
            }
            if !ok {
                c.hint = "收藏保存失败，原记录未变更";
                return;
            }
            c.favorites = next;
            c.hint = if add {
                "已收藏到本机"
            } else {
                "已取消收藏"
            };
            if c.saved_view {
                let pos = c.selected;
                c.filter(&s.query.text);
                c.selected = pos.min(c.visible.len().saturating_sub(1));
            }
        };
        if crate::visual() {
            finish(self, true);
            return;
        }
        let handle = self.handle.clone();
        thread::spawn(move || {
            let ok = possu_platform::paths::config_dir()
                .is_some_and(|dir| clipboard::save_favorites(&dir, &entries).is_ok());
            handle.update(move |s, _| finish(s, ok));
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
            Key::Escape if !self.query.text.is_empty() => {
                self.query.clear();
                self.clips.filter("");
            }
            Key::Escape => self.dismiss(tx),
            Key::Tab if event.mods.ctrl => self.switch_clips(!self.clips.saved_view, tx),
            _ if system::chord(event).as_deref() == Some("Ctrl+D") => self.favorite_clip(),
            _ if system::chord(event).as_deref() == Some("Ctrl+R") => self.toggle_recording(tx),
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
    fn empty_bin_after_confirmation(
        &mut self,
        job: Option<impl FnOnce() -> bool + Send + 'static>,
    ) {
        let Some(job) = self.clips.bin.confirmed(job) else {
            return;
        };
        let handle = self.handle.clone();
        if thread::Builder::new()
            .spawn(move || {
                let result = job();
                handle.update(move |s, _| s.clips.bin = result);
            })
            .is_err()
        {
            self.clips.bin = BinStatus::Failed;
        }
    }
    pub(super) fn clip_action(&mut self, tx: &mut Tx, copy: bool) {
        let Some(i) = self.clips.current() else {
            return;
        };
        if let Some(item) = self.clips.items.get(i) {
            let target = self.clips.target;
            let epoch = self.clips.epoch;
            tx.copy_then(item.content.clone(), move |s: &mut Launcher, result, tx| {
                if s.clips.epoch != epoch {
                    return;
                }
                if result.is_err() {
                    s.clips.hint = "复制失败"
                } else {
                    if !copy && !target.is_empty() {
                        s.dismiss(tx);
                        paste(target);
                        return;
                    }

                    s.clips.hint = "已复制到剪贴板";
                }
            });
            return;
        }
        if copy || self.clips.bin_open() {
            return;
        }
        if i == self.clips.items.len() + 2 {
            if self.clips.bin.begin() {
                self.clips.dialog = Default::default();
            }
            return;
        }
        if crate::visual() {
            return;
        }
        match i - self.clips.items.len() {
            0 if !self.clips.confirm => self.clips.confirm = true,
            0 => {
                self.clips.confirm = false;
                if possu_platform::shell::lock_job().is_some_and(|lock| lock()) {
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
                    .child(t.small(if c.saved_view {
                        "已收藏（本机）"
                    } else if is_clip {
                        "最近剪贴板记录"
                    } else {
                        "快捷系统命令"
                    }))
                    .child(spacer())
                    .child(t.small(if is_clip && !c.saved_view {
                        format!("{count} 项 · 仅内存")
                    } else {
                        format!("{count} 项")
                    })),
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
            if let Some(preview) = &c.previews[i] {
                item = preview.row(item, t, anim, &v.time);
            } else if let Content::Text(body) = &v.content {
                let mut symbol = icon(kind(body).0, 17.).color(t.accent);
                if let Some(code) = body.strip_prefix('#')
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
                                body.lines()
                                    .next()
                                    .unwrap_or("")
                                    .chars()
                                    .take(90)
                                    .collect::<String>(),
                            ),
                        )
                        .child(t.small(format!("{} · {}", v.time, v.source))),
                );
            }
            if c.favorites.contains(&i) {
                item = item.child(label("★", 14., 500., t.accent));
            }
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
        .gap(5.);
    if let Some(i) = c.current() {
        if let Some(v) = c.items.get(i) {
            if let Some(preview) = &c.previews[i] {
                pane = preview.pane(pane, t, v, c.qr.get(&i).and_then(|text| text.as_deref()));
            } else if let Content::Text(body) = &v.content {
                pane = pane
                    .child(label(kind(body).1, 13., 600., t.accent))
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
                                text(body.chars().take(4096).collect::<String>())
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
                                    .child(t.body(format!("{} 个字符", body.chars().count()))),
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
            }
            let copy_only = c.target.is_empty();

            for (n, (name, key)) in [
                (
                    if copy_only {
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
                (
                    if c.favorites.contains(&i) {
                        "取消收藏"
                    } else {
                        "收藏到本机"
                    },
                    "Ctrl+D",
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
                            if n == 3 {
                                s.favorite_clip()
                            } else if n == 2 {
                                s.pin_clip()
                            } else {
                                s.clip_action(tx, n == 1)
                            }
                        }),
                );
            }
        } else {
            let bin = (i == c.items.len() + 2).then_some(c.bin);
            let (label, busy) = (bin.map(BinStatus::label), bin == Some(BinStatus::Running));
            pane = pane
                .child(t.body(COMMANDS[i - c.items.len()]))
                .child(t.small(if let Some(label) = label {
                    label
                } else if c.confirm {
                    "再次确认将锁定屏幕"
                } else {
                    "快捷命令"
                }))
                .child(t.button(
                    if busy {
                        "清空中…"
                    } else if c.confirm {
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
    let mut controls = row().w_full().h(34.).px(16.).center_y().gap(4.).fill(t.bg);
    for (saved, title) in [(false, "全部历史（内存）"), (true, "★ 已收藏（本机）")]
    {
        let active = c.saved_view == saved;
        controls = controls.child(
            row()
                .key(if saved { "saved-clips" } else { "recent-clips" })
                .px(9.)
                .h(24.)
                .center()
                .radius(12.)
                .fill(if active { t.selected } else { t.panel })
                .hover(t.selected)
                .child(label(
                    title,
                    12.,
                    500.,
                    if active { t.accent } else { t.sub },
                ))
                .on_press(move |s: &mut Launcher, tx: &mut Tx| s.switch_clips(saved, tx)),
        );
    }
    let recording = s.prefs.auto_clipboard;
    controls = controls.child(spacer()).child(
        row()
            .key("clip-monitor")
            .px(8.)
            .h(25.)
            .radius(13.)
            .center()
            .gap(5.)
            .fill(if recording { t.selected } else { t.panel })
            .hover(t.selected)
            .child(
                el().size(6., 6.)
                    .radius(3.)
                    .fill(if recording { t.accent } else { t.sub }),
            )
            .child(t.small(if recording {
                "自动记录：已开启"
            } else {
                "自动记录：已暂停（隐私保护）"
            }))
            .child(t.small("Ctrl+R"))
            .on_press(Launcher::toggle_recording),
    );
    col()
        .w_full()
        .grow(1.)
        .child(controls)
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
                .child(t.hint("Ctrl+Tab", "切换收藏"))
                .child(spacer())
                .child(t.hint("Esc", "关闭").on_press(Launcher::dismiss)),
        )
}
#[cfg(feature = "visual-test")]
impl State {
    pub fn copied_matches(&self, i: usize, content: Option<Content>) -> bool {
        self.current() == Some(i) && content.as_ref() == Some(&self.items[i].content)
    }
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
            content: Content::Text(body.into()),
            source: ["Chrome", "VS Code", "Figma"][i].into(),
            time: "今天 14:32".into(),
        })
        .collect();
        if fixtures::screen() == "clip-media" {
            let logo = cpui::Bitmap::from_png(possu_core::asset!("assets/possu.png")).unwrap();
            let (w, h) = logo.size();
            let objects = [
                Content::image(w, h, logo.rgba().to_vec()).unwrap(),
                Content::Files(vec!["Projects/项目说明.pdf".into()]),
                Content::Files(vec![
                    "Workspace/设计.fig".into(),
                    "Workspace/文档.md".into(),
                    "Workspace/app.rs".into(),
                ]),
            ];
            for (i, content) in objects.into_iter().enumerate() {
                self.items.insert(
                    i,
                    Item {
                        id: format!("media-{i}"),
                        content,
                        source: "Possu".into(),
                        time: "今天 14:35".into(),
                    },
                );
            }
        }
        self.history_len = self.items.len();
        self.previews = self.items.iter().map(media::Preview::prepare).collect();
        self.filter("");
        if fixtures::screen() == "bin-dialog" {
            self.selected = self.visible.len() - 1;
            assert!(self.bin.begin());
        }
    }
}
