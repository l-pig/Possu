//! Stitch T130. Reuse the general pane and its existing animated controls.
use super::*;
use learning::{Action, Mode};
const MODES: [(Mode, &str); 3] = [
    (Mode::Off, "关闭学习与个性化"),
    (Mode::Paused, "暂停记录（沿用已有排序）"),
    (Mode::Active, "学习并个性化排序"),
];

impl Launcher {
    fn send_learning(&mut self, action: Action) {
        self.learning.status = "";
        if crate::visual() {
            if matches!(action, Action::Clear) {
                self.learning.summary = Some((0, 0));
                self.learning.status = "已清除本机搜索习惯学习数据";
            }
            return;
        }
        if !self
            .worker
            .as_ref()
            .is_some_and(|w| w.send(index::Request::Learn(action)).is_ok())
        {
            self.learning.status = "学习服务不可用";
        }
        if !self.clips.active {
            self.search();
        }
    }
    fn choose_learning(&mut self, mode: Mode) {
        self.learning.confirm = false;
        self.learning.focus_clear = false;
        self.learning.focus = None;
        if self.prefs.learning == mode {
            return;
        }
        self.prefs.learning = mode;
        self.save_settings(false);
        self.send_learning(Action::Set(mode));
    }
    fn clear_learning(&mut self) {
        self.learning.focus = None;
        if self.learning.confirm {
            self.learning.confirm = false;
            self.learning.focus_clear = false;
            self.send_learning(Action::Clear);
        } else {
            self.learning.confirm = true;
            self.learning.focus_clear = false;
        }
    }
    pub(super) fn learning_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if e.mods.ctrl || e.mods.alt || e.logo {
            return false;
        }
        let accept = e.key == Key::Enter || matches!(&e.key,Key::Text(t) if t==" ");
        if self.learning.confirm {
            if e.key == Key::Escape || (accept && !self.learning.focus_clear) {
                self.learning.confirm = false;
                self.learning.focus_clear = false;
            } else if accept {
                self.clear_learning();
            } else if matches!(e.key, Key::Tab | Key::Left | Key::Right) {
                self.learning.focus_clear = !self.learning.focus_clear;
            }
            return true;
        }
        if e.key == Key::Tab {
            self.learning.focus_clear = self.learning.focus.is_some();
            self.learning.focus = (!self.learning.focus_clear).then_some(self.prefs.learning);
            tx.scroll_into_view("learning-clear");
            return true;
        }
        if self.learning.focus_clear && accept {
            self.clear_learning();
            return true;
        }
        if let Some(mode) = self.learning.focus {
            if accept {
                self.choose_learning(mode);
                self.learning.focus = Some(mode);
                return true;
            }
            if matches!(e.key, Key::Left | Key::Right) {
                let i = MODES.iter().position(|(m, _)| *m == mode).unwrap();
                let step = if e.key == Key::Left { 2 } else { 1 };
                self.learning.focus = Some(MODES[(i + step) % 3].0);
                return true;
            }
        }
        false
    }
}

pub(super) fn group_view(s: &Launcher, t: Theme, anim: &animation::State) -> El {
    let panel = &s.learning;
    let mut modes = row()
        .h(34.)
        .px(3.)
        .center_y()
        .radius(8.)
        .gap(2.)
        .fill(t.bg)
        .border(1., t.line);
    for (mode, name) in MODES {
        let active = s.prefs.learning == mode;
        let mut button = row()
            .key(format!("learning-{mode:?}"))
            .h(26.)
            .px(12.)
            .radius(6.)
            .center()
            .hover(t.selected);
        if active {
            button = button.fill(t.panel);
        }
        if panel.focus == Some(mode) {
            button = button.border(1., t.accent);
        }
        modes = modes.child(
            button
                .child(label(
                    name,
                    12.,
                    if active { 600. } else { 500. },
                    if active { t.accent } else { t.sub },
                ))
                .on_press(move |s: &mut Launcher, _: &mut Tx| s.choose_learning(mode)),
        );
    }
    let summary = match panel.summary {
        Some((n, b)) => format!("已保存 {n} 条统计 · 数据库占用约 {} KB", b.div_ceil(1024)),
        None => "暂无统计信息".to_owned(),
    };
    let red = if t.dark { rgb(0xfca5a5) } else { rgb(0xdc2626) };
    let mut clear_row = anim.line(2, 3, t).key("learning-clear");
    if panel.confirm {
        let mut cancel = nav_button(t, "取消", |s, _| {
            s.learning.confirm = false;
            s.learning.focus_clear = false;
        })
        .key("learning-cancel");
        if !panel.focus_clear {
            cancel = cancel.border(1., t.accent);
        }
        clear_row = clear_row
            .child(desc(
                t,
                "确认仅清除本机搜索习惯学习数据？",
                "不影响搜索词、置顶推荐与索引设置",
            ))
            .child(cancel);
    } else {
        clear_row = clear_row.child(desc(
            t,
            "清除学习数据",
            "仅清空本机学习权重与打开统计，不影响其他本地记录",
        ));
    }
    let danger = row()
        .key("learning-delete")
        .px(13.)
        .h(32.)
        .center()
        .radius(7.)
        .fill(if panel.confirm {
            rgb(0xdc2626)
        } else {
            rgb(0xef4444).alpha(0.06)
        })
        .border(
            1.,
            if panel.focus_clear {
                t.accent
            } else {
                rgb(0xef4444).alpha(0.25)
            },
        )
        .hover(if panel.confirm {
            rgb(0xb91c1c)
        } else {
            rgb(0xef4444).alpha(0.15)
        })
        .child(label(
            if panel.confirm {
                "确认清除"
            } else {
                "清除学习数据"
            },
            12.,
            600.,
            if panel.confirm { rgb(0xffffff) } else { red },
        ))
        .on_press(|s: &mut Launcher, _: &mut Tx| s.clear_learning());
    let badge = |name: &str| {
        row()
            .h(20.)
            .px(7.)
            .radius(10.)
            .center_y()
            .fill(if t.dark { t.bg } else { rgb(0xf1f5f9) })
            .child(label(name, 11., 600., t.sub))
    };
    let body = t
        .surface()
        .radius(12.)
        .child(
            anim.line(2, 0, t)
                .child(desc(
                    t,
                    "开启本机搜索习惯学习",
                    "仅统计成功打开的结果，搜索词与路径以摘要保存，不上传",
                ))
                .child(anim.toggle(t, 4, |s, _| {
                    s.choose_learning(if s.prefs.learning == Mode::Off {
                        Mode::Active
                    } else {
                        Mode::Off
                    })
                })),
        )
        .child(t.rule())
        .child(
            anim.line(2, 1, t)
                .child(desc(
                    t,
                    "学习与排序状态",
                    "暂停时停止记录，继续使用已有排序",
                ))
                .child(modes),
        )
        .child(t.rule())
        .child(
            anim.line(2, 2, t)
                .child(desc(t, "本机学习数据摘要", &summary))
                .child(if panel.status.is_empty() {
                    badge("只读")
                } else {
                    t.small(panel.status)
                }),
        )
        .child(t.rule())
        .child(clear_row.child(danger));
    anim.group(
        2,
        col()
            .w_full()
            .gap(8.)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(label("搜索习惯学习（本机）", 12., 600., t.sub))
                    .child(spacer())
                    .child(badge("初始关闭 · 仅本机摘要")),
            )
            .child(body),
    )
}

#[test]
fn mode_round_trip() {
    assert_eq!(Preferences::decode(Profile::default()).learning, Mode::Off);
    assert_eq!(
        Preferences::decode(Profile::legacy("learning=unknown")).learning,
        Mode::Off
    );
    for (mode, _) in MODES {
        let mut p = Preferences::decode(Profile::default());
        p.learning = mode;
        assert_eq!(Preferences::decode(p.encode()).learning, mode);
    }
}
