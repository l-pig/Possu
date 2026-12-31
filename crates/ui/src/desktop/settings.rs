pub(super) mod animation;
mod habits;
pub(super) mod resources;
mod transition;
use super::*;
#[cfg(feature = "windows-integration")]
use possu_platform::pin_shortcut::{self, INDEX as PIN_KEY};
#[cfg(not(feature = "windows-integration"))]
const PIN_KEY: usize = 8;
pub(super) const DIRECT_START: usize = PIN_KEY + 1;
use super::{icons::*, ui::*};

use possu_core::preferences::Profile;
use std::{collections::HashSet, fs, io};

#[derive(Default)]
pub(super) struct Preferences {
    pub(super) load_failed: bool,
    pub(super) keys: Vec<String>,
    pub(super) direct: Vec<PathBuf>,
    pub(super) disabled_keys: [bool; 4],
    pub(super) tray: bool,
    pub(super) hide_blur: bool,
    pub(super) low_memory: bool,
    pub(super) unload_idle: bool,
    pub(super) release_search: bool,
    pub(super) standby: bool,
    pub(super) auto_clipboard: bool,
    pub(super) learning: learning::Mode,
    pub(super) theme: usize,
    disabled: HashSet<PathBuf>,
    extra: Vec<PathBuf>,
    rules: Vec<String>,
    pub(super) keep_query: bool,
    pub(super) compact: bool,
    pub(super) manual: bool,
}

fn config_dir() -> io::Result<PathBuf> {
    possu_platform::paths::config_dir().ok_or_else(|| io::ErrorKind::NotFound.into())
}

fn show_font_license(s: &mut Launcher, _: &mut Tx) {
    let open = || -> io::Result<bool> {
        if let Some(root) = possu_core::resources::root() {
            return Ok(system::shell_open(
                &root.join("licenses/HarmonyOS-Sans.txt"),
            ));
        }
        let license = possu_core::asset_text!("assets/fonts/harmonyos-sans/LICENSE.txt");
        let path = config_dir()?.join("HarmonyOS-Sans-LICENSE.txt");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, license.trim_end_matches('\0'))?;
        Ok(system::shell_open(&path))
    };
    if !crate::visual() && !matches!(open(), Ok(true)) {
        s.settings_error = "无法打开 HarmonyOS Sans 字体许可";
    }
}

impl Preferences {
    pub(super) fn load() -> Self {
        if crate::visual() {
            return Self::decode(Profile::default());
        }
        match config_dir().and_then(|root| Profile::load(&root)) {
            Ok(profile) => Self::decode(profile),
            Err(_) => {
                let mut prefs = Self::decode(Profile::default());
                prefs.load_failed = true;
                prefs
            }
        }
    }

    // Pins register their own restore key only while passing clicks through.
    pub(super) fn global_keys(&self) -> impl Iterator<Item = usize> + use<> {
        (0..2)
            .chain(cfg!(feature = "screen-tools").then_some(7))
            .chain(DIRECT_START..self.keys.len())
    }

    fn decode(profile: Profile) -> Self {
        let mut prefs = Self {
            keys: [
                "Alt+Space",
                "Ctrl+Shift+V",
                "Tab",
                "Ctrl+Enter",
                "Ctrl+C",
                "Ctrl+T",
                "Ctrl+P",
                "", // Optional global screenshot shortcut
                #[cfg(feature = "windows-integration")]
                pin_shortcut::DEFAULT,
                #[cfg(not(feature = "windows-integration"))]
                "",
            ]
            .map(str::to_string)
            .to_vec(),
            release_search: true,
            standby: true,
            tray: true,
            ..Self::default()
        };
        for (kind, value) in profile.settings {
            match kind.as_str() {
                "theme" => prefs.theme = value.parse::<usize>().unwrap_or(0).min(2),
                "tray" => prefs.tray = value == "true",
                "hide" => prefs.hide_blur = value == "true",
                "learning" => {
                    prefs.learning = match value.as_str() {
                        "active" => learning::Mode::Active,
                        "paused" => learning::Mode::Paused,
                        _ => learning::Mode::Off,
                    }
                }
                "auto_clipboard" => prefs.auto_clipboard = value == "true",
                "standby" => prefs.standby = value == "true",
                "release_search" => prefs.release_search = value == "true",
                "unload_idle" => prefs.unload_idle = value == "true",
                "low_memory" => prefs.low_memory = value == "true",
                "manual" => prefs.manual = value == "true",
                "compact" => prefs.compact = value == "true",
                "keep" => prefs.keep_query = value == "true",
                _ => {}
            }
        }
        for (i, key) in profile.keys.into_iter().enumerate() {
            if let Some(key) = key {
                #[cfg(feature = "windows-integration")]
                if i == PIN_KEY && pin_shortcut::check(&key, false).is_err() {
                    continue;
                }
                prefs.keys[i] = key;
            }
        }
        prefs.disabled_keys = profile.disabled_keys;
        for (key, path) in profile.direct {
            prefs.keys.push(key);
            prefs.direct.push(path);
        }
        prefs.extra = profile.extra;
        prefs.disabled = profile.disabled;
        prefs.rules = profile.rules;
        prefs
    }

    fn save(&self) -> io::Result<()> {
        if crate::visual() {
            return Ok(());
        }
        // Never write defaults over an unreadable profile after a transient load failure.
        if self.load_failed {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.encode().save(&config_dir()?)
    }

    fn encode(&self) -> Profile {
        let learning = match self.learning {
            learning::Mode::Active => "active",
            learning::Mode::Paused => "paused",
            learning::Mode::Off => "off",
        };
        Profile {
            settings: [
                ("keep", self.keep_query.to_string()),
                ("compact", self.compact.to_string()),
                ("low_memory", self.low_memory.to_string()),
                ("learning", learning.into()),
                ("auto_clipboard", self.auto_clipboard.to_string()),
                ("standby", self.standby.to_string()),
                ("release_search", self.release_search.to_string()),
                ("unload_idle", self.unload_idle.to_string()),
                ("manual", self.manual.to_string()),
                ("theme", self.theme.to_string()),
                ("tray", self.tray.to_string()),
                ("hide", self.hide_blur.to_string()),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect(),
            keys: std::array::from_fn(|i| self.keys.get(i).cloned()),
            disabled_keys: self.disabled_keys,
            direct: self
                .keys
                .iter()
                .skip(DIRECT_START)
                .zip(&self.direct)
                .filter(|(k, _)| !k.is_empty())
                .map(|(k, p)| (k.clone(), p.clone()))
                .collect(),
            extra: self.extra.clone(),
            disabled: self.disabled.clone(),
            rules: self.rules.clone(),
        }
    }
}

impl Launcher {
    pub(super) fn scan_options(&self) -> (Vec<(PathBuf, bool)>, Vec<String>) {
        let mut roots: Vec<_> = self
            .roots
            .iter()
            .cloned()
            .chain(
                self.prefs
                    .extra
                    .iter()
                    .filter(|_| self.prefs.manual)
                    .cloned()
                    .map(|p| (p, false)),
            )
            .filter(|(p, _)| !self.prefs.disabled.contains(p))
            .collect();
        roots.sort_by_key(|(p, menu)| (p.components().count(), *menu));
        let mut selected: Vec<(PathBuf, bool)> = Vec::new();
        for (path, menu) in roots {
            if !selected
                .iter()
                .any(|(base, apps)| path.starts_with(base) && (!apps || menu))
            {
                selected.push((path, menu));
            }
        }
        let mut rules = self.prefs.rules.clone();
        rules.extend(
            self.prefs
                .disabled
                .iter()
                .filter(|p| {
                    p.parent().is_some() && selected.iter().any(|(base, _)| p.starts_with(base))
                })
                .map(|p| format!("{}/", p.to_string_lossy().replace('\\', "/").to_lowercase())),
        );
        // HashSet iteration changes between processes. Keep the cache key stable.
        rules[self.prefs.rules.len()..].sort_unstable();
        (selected, rules)
    }

    pub(super) fn show_settings(&mut self, tx: &mut Tx) {
        self.enter_settings(0, tx);
    }

    pub(super) fn enter_settings(&mut self, section: usize, tx: &mut Tx) {
        if self.transform.is_some() {
            self.reset_transform();
            self.search();
        }
        self.cancel_recording();
        self.clips.cancel_confirmation();
        self.settings_error = "";
        self.learning.focus = None;
        self.learning.focus_clear = false;
        self.learning.confirm = false;
        self.settings = Some(section);
        tx.scroll = None;
        self.sync_size(tx);
        tx.focus("preferences", false);
    }

    fn close_settings(&mut self, tx: &mut Tx) {
        self.settings = None;
        self.cancel_recording();
        self.sync_size(tx);
        if self.clips.active {
            self.clips.reveal_selection(tx);
        } else if !self.hits.is_empty() {
            tx.scroll_into_view(format!("result-{}", self.selected));
        }
        tx.focus("search", false);
    }

    pub(super) fn save_settings(&mut self, rebuild: bool) {
        self.settings_error = if self.prefs.save().is_err() {
            "保存失败，仅本次有效"
        } else {
            ""
        };
        if rebuild {
            self.refresh();
        }
    }

    fn add_folder(&mut self, tx: &mut Tx) {
        tx.open_folder(|s: &mut Launcher, result, _| match result {
            Ok(Some(path)) => {
                s.prefs.disabled.remove(&path);
                if !s.prefs.extra.contains(&path) && !s.roots.iter().any(|(p, _)| p == &path) {
                    s.prefs.extra.push(path);
                }
                s.save_settings(true);
            }
            Err(_) => s.settings_error = "无法打开文件夹选择器",
            _ => {}
        });
    }

    fn add_rule(&mut self, tx: &mut Tx) {
        let rule = self.rule.text.trim().replace('\\', "/").to_lowercase();
        if !rule.is_empty() && !rule.contains(['\n', '\r']) && !self.prefs.rules.contains(&rule) {
            self.prefs.rules.push(rule);
            self.save_settings(true);
        }
        self.rule.clear();
        tx.focus("rule", false);
    }
}

impl Launcher {
    fn index_locations(&self) -> impl Iterator<Item = &PathBuf> {
        self.roots
            .iter()
            .map(|r| &r.0)
            .chain(self.prefs.extra.iter().filter(|_| self.prefs.manual))
    }
}

fn group(t: Theme, anim: &animation::State, i: usize, name: &str, body: El) -> El {
    anim.group(
        i,
        col()
            .w_full()
            .gap(8.)
            .child(label(name, 12., 600., t.sub))
            .child(body),
    )
}
fn indicator(t: Theme, on: bool) -> El {
    el().size(40., 22.)
        .radius(11.)
        .fill(if on {
            rgb(brand::BRAND)
        } else {
            t.sub.alpha(0.28)
        })
        .child(
            el().absolute()
                .top(3.)
                .left(if on { 21. } else { 3. })
                .size(16., 16.)
                .radius(8.)
                .fill(rgb(0xffffff)),
        )
}
fn line(t: Theme) -> El {
    row()
        .w_full()
        .px(16.)
        .h(56.)
        .center_y()
        .gap(10.)
        .hover(t.bg)
}
fn desc(t: Theme, name: &str, hint: &str) -> El {
    let mut c = col().grow(1.).gap(3.).child(label(name, 13.5, 600., t.ink));
    if !hint.is_empty() {
        c = c.child(t.small(hint));
    }
    c
}
fn symbol(g: &'static Icon, t: Theme) -> El {
    el().size(34., 34.)
        .radius(8.)
        .center()
        .fill(t.selected)
        .child(icon(g, 18.).color(t.accent))
}
fn running_badge(t: Theme) -> El {
    let emerald = rgb(0x10b981);
    let mint = rgb(0x34d399);
    let (bg, border, ink, dot, halo) = if t.dark {
        (
            emerald.alpha(0.14),
            mint.alpha(0.28),
            mint,
            mint,
            mint.alpha(0.22),
        )
    } else {
        (
            rgb(0xecfdf5),
            rgb(0xa7f3d0),
            rgb(0x047857),
            emerald,
            emerald.alpha(0.18),
        )
    };
    // The 2px halo extends into the dot's 8px inset and 6px text gap.
    row().center_y().child(
        row()
            .h(18.)
            .px(7.)
            .gap(4.)
            .center_y()
            .radius(9.)
            .fill(bg)
            .border(1., border)
            .child(
                el().size(10., 10.)
                    .radius(5.)
                    .center()
                    .fill(halo)
                    .child(el().size(6., 6.).radius(3.).fill(dot)),
            )
            .child(label("运行中", 11.5, 500., ink)),
    )
}

fn index_page(s: &Launcher, t: Theme, mut pane: El, anim: &animation::State) -> El {
    let value = |text: &str| label(text, 15., 650., t.ink);
    let engine = if s.index_asleep {
        value("●  索引已释放")
    } else if s.deferred {
        if cfg!(feature = "windows-integration") {
            value("●  全盘按需加载")
        } else {
            value("●  目录按需加载")
        }
    } else if s.loading {
        value("●  正在加载索引")
    } else if s.watch_incomplete {
        value("部分变更需按 F5 刷新")
    } else if !s.ntfs.is_empty() || s.watcher.is_some() {
        running_badge(t)
    } else {
        value("手动刷新")
    };
    let mut stats = anim.row(0, 0, row()).w_full().gap(10.);
    for (name, value, hint) in [
        (
            if s.deferred {
                "首页项目"
            } else {
                "已索引项目"
            },
            value(&resources::number(s.counts.values().sum())),
            "按当前启用范围统计",
        ),
        ("最近更新时间", value(&s.updated), "本地时间"),
        (
            "上次索引耗时",
            value(
                &s.scan_ms
                    .map(|ms| format!("{ms} ms"))
                    .unwrap_or_else(|| "—".into()),
            ),
            "扫描与加载",
        ),
        ("本地引擎状态", engine, "按 F5 刷新索引"),
    ] {
        stats = stats.child(
            t.surface()
                .radius(10.)
                .w((PANE_WIDTH - 3. * 10.) / 4.)
                .padding(11.)
                .gap(3.)
                .child(t.small(name))
                .child(value)
                .child(t.small(hint)),
        );
    }
    pane = pane.child(anim.group(0, stats));
    let mut mode = anim.row(1, 0, line(t)).h(62.).child(desc(
        t,
        if cfg!(any(
            feature = "windows-integration",
            feature = "native-index"
        )) {
            "自动索引本地磁盘"
        } else {
            "自动索引常用目录"
        },
        if s.prefs.manual {
            "监测已启用的目录，变更后自动刷新索引"
        } else {
            if cfg!(any(
                feature = "windows-integration",
                feature = "native-index"
            )) {
                "自动发现固定磁盘，关闭后可添加和管理自定义目录"
            } else {
                "自动发现应用和常用目录，关闭后可管理自定义目录"
            }
        },
    ));
    if s.prefs.manual {
        mode = mode.child(
            row()
                .h(30.)
                .px(10.)
                .gap(6.)
                .center_y()
                .radius(7.)
                .border(1., t.line)
                .hover(t.selected)
                .child(icon(&CREATE_NEW_FOLDER, 16.).color(t.accent))
                .child(t.body("添加文件夹"))
                .on_press(Launcher::add_folder),
        );
    }
    let mut folders = t
        .surface()
        .radius(10.)
        .child(mode.child(anim.toggle(t, 0, |s, _| {
            s.prefs.manual = !s.prefs.manual;
            s.save_settings(true);
        })));
    for (idx, path) in s.index_locations().enumerate() {
        let target = path.clone();
        let enabled = !s.prefs.disabled.contains(path);
        let backend = if !enabled {
            "已停用"
        } else if s.index_asleep {
            "再次搜索时恢复"
        } else if s.deferred {
            if cfg!(any(
                feature = "windows-integration",
                feature = "native-index"
            )) {
                "首次搜索时加载全盘索引"
            } else {
                "首次搜索时加载目录索引"
            }
        } else if s.journal_only.contains(path) {
            "目录扫描 + USN"
        } else if s.ntfs.contains(path) || s.restored.contains(path) {
            "NTFS MFT + USN"
        } else if s.watched.contains(path) || s.prefs.manual {
            "目录扫描"
        } else {
            "正在检测索引方式…"
        };
        let restored = if enabled && !s.index_asleep && !s.deferred && s.restored.contains(path) {
            " · 已从缓存恢复"
        } else {
            ""
        };
        let count = resources::number(s.counts.get(path).copied().unwrap_or_default());
        let mut item = anim.row(1, idx + 1, line(t)).h(52.).child(
            desc(
                t,
                &path.display().to_string(),
                &format!("{count} 项    {backend}{restored}"),
            )
            .label(path.display().to_string()),
        );
        if let Some(i) = idx.checked_sub(s.roots.len()) {
            item = item.child(t.touch(&CLOSE, "移除目录", move |s, _| {
                let p = s.prefs.extra.remove(i);
                s.prefs.disabled.remove(&p);
                s.save_settings(true);
            }));
        }
        folders =
            folders
                .child(t.rule())
                .child(item.child(anim.toggle(t, idx + 1, move |s, _| {
                    if !s.prefs.disabled.remove(&target) {
                        s.prefs.disabled.insert(target.clone());
                    }
                    s.save_settings(true);
                })));
    }
    let mut rules = t
        .surface()
        .radius(10.)
        .padding(12.)
        .gap(10.)
        .label("匹配通配符或目录名称的项目会被忽略。星号可跨目录匹配。");
    for (n, chunk) in s.prefs.rules.chunks(4).enumerate() {
        let mut chips = row().gap(8.);
        for (j, rule) in chunk.iter().enumerate() {
            chips = chips.child(
                row()
                    .w(154.)
                    .h(30.)
                    .px(6.)
                    .center_y()
                    .radius(6.)
                    .fill(t.bg)
                    .child(col().grow(1.).child(t.small(rule)))
                    .child(t.touch(&CLOSE, "移除规则", move |s, _| {
                        s.prefs.rules.remove(n * 4 + j);
                        s.save_settings(true);
                    })),
            );
        }
        rules = rules.child(anim.row(2, n, chips));
    }
    let field = text_input(&s.rule, TextStyle::new(14., 400.))
        .key("rule")
        .grow(1.)
        .color(t.ink)
        .placeholder("输入要排除的文件夹或文件模式，例如 *.tmp", t.sub)
        .on_edit(|s: &mut Launcher| &mut s.rule)
        .on_submit(Launcher::add_rule);
    let rules = rules.child(
        anim.row(2, s.prefs.rules.len().div_ceil(4), row())
            .w_full()
            .gap(12.)
            .child(
                row()
                    .grow(1.)
                    .h(36.)
                    .center_y()
                    .px(10.)
                    .radius(7.)
                    .border(1., t.line)
                    .child(field),
            )
            .child(
                row()
                    .h(36.)
                    .center_y()
                    .px(12.)
                    .radius(7.)
                    .gap(6.)
                    .fill(t.bg)
                    .hover(t.selected)
                    .child(icon(&ADD, 17.).color(t.ink))
                    .child(t.body("添加规则"))
                    .on_press(Launcher::add_rule),
            ),
    );
    pane.child(group(t, anim, 1, "索引模式与目录", folders))
        .child(group(t, anim, 2, "排除文件类型与路径通配规则", rules))
}
fn appearance(s: &Launcher, t: Theme, anim: &animation::State, pane: El) -> El {
    let mut previews = row().w_full().padding(14.).gap(10.);
    for (i, name) in [
        "浅色模式",
        "深色模式",
        if cfg!(feature = "windows-integration") {
            "跟随 Windows"
        } else {
            "跟随系统"
        },
    ]
    .iter()
    .enumerate()
    {
        let active = s.prefs.theme == i;
        let mut sample = row()
            .w_full()
            .h(54.)
            .radius(5.)
            .clip_rounded(5.)
            .border(1., t.line);
        for j in 0..if i == 2 { 2 } else { 1 } {
            let dark = i == 1 || j == 1;
            let mut half = col()
                .grow(1.)
                .h_full()
                .padding(9.)
                .gap(6.)
                .fill(rgb(if dark { 0x0f172a } else { 0xf7f9fb }));
            for (n, w) in [0.45, 0.74].iter().enumerate() {
                half = half.child(
                    el().h(8.)
                        .w(if i == 2 { 74. * w } else { 180. * w })
                        .radius(3.)
                        .fill(if n == 0 {
                            rgb(brand::BRAND)
                        } else {
                            rgb(0x98a1b0).alpha(0.48)
                        }),
                );
            }
            sample = sample.child(half);
        }
        let foot = row().w_full().center_y().child(label(
            *name,
            13.,
            550.,
            if active { t.accent } else { t.ink },
        ));
        let foot = foot.child(spacer()).child(anim.check(i, t));
        previews = previews.child(
            anim.theme_card(
                i,
                col()
                    .w(THEME_WIDTH)
                    .padding(8.)
                    .gap(8.)
                    .radius(8.)
                    .fill(if active { t.selected } else { t.panel })
                    .border(if active { 2. } else { 1. }, anim.border(i, t))
                    .child(sample)
                    .child(foot),
            )
            .on_press(move |s: &mut Launcher, _: &mut Tx| {
                s.prefs.theme = i;
                s.save_settings(false);
            }),
        );
    }
    let pane = pane.child(group(
        t,
        anim,
        0,
        "主题模式",
        t.surface().radius(10.).child(anim.row(0, 0, previews)),
    ));
    let mut segments = row()
        .padding(3.)
        .radius(7.)
        .fill(t.line.alpha(0.6))
        .child(anim.segment(t));
    for (j, v) in ["舒适", "紧凑"].into_iter().enumerate() {
        segments = segments.child(
            row()
                .key(format!("setting-segment-1-{j}"))
                .h(28.)
                .w(48.)
                .radius(5.)
                .center()
                .child(anim.segment_label(j, v, t))
                .on_press(move |s: &mut Launcher, _: &mut Tx| {
                    s.prefs.compact = j == 1;
                    s.save_settings(false);
                }),
        );
    }
    let panel = t
        .surface()
        .radius(10.)
        .child(
            anim.line(1, 0, t)
                .child(desc(t, "列表密度", "调整搜索结果的垂直间距"))
                .child(segments),
        )
        .child(t.rule())
        .child(
            anim.line(1, 1, t)
                .child(desc(
                    t,
                    "减少动画效果",
                    if cfg!(feature = "windows-integration") {
                        "跟随 Windows 的动画效果设置"
                    } else {
                        "跟随系统动画设置"
                    },
                ))
                .child(indicator(t, !anim.enabled)),
        );
    pane.child(group(t, anim, 1, "密度与动效", panel))
}
fn performance(s: &Launcher, t: Theme, pane: El, anim: &animation::State) -> El {
    let hint = if s.low_memory != s.prefs.low_memory {
        "已保存，重启 Possu 后生效。下方显示当前运行策略"
    } else {
        if cfg!(any(
            feature = "windows-integration",
            feature = "native-index"
        )) {
            "按需加载全盘索引，切换后需重启 Possu"
        } else {
            "按需加载目录索引，切换后需重启 Possu"
        }
    };
    let standby = if s.low_memory && cfg!(feature = "windows-integration") {
        anim.toggle(t, 1, |s, _| {
            s.prefs.standby = !s.prefs.standby;
            s.save_settings(false);
        })
    } else {
        indicator(t, false).opacity(0.5)
    };
    let policies = t
        .surface()
        .child(
            anim.line(0, 0, t)
                .child(desc(t, "低内存模式", hint))
                .child(anim.toggle(t, 0, |s, _| {
                    s.prefs.low_memory = !s.prefs.low_memory;
                    s.save_settings(false);
                })),
        )
        .child(t.rule())
        .child(
            anim.line(0, 1, t)
                .child(desc(
                    t,
                    "轻量待机",
                    if !cfg!(feature = "windows-integration") {
                        "当前环境不可用"
                    } else if s.low_memory {
                        "隐藏 6 秒后退出界面进程，保留托盘与快捷键，唤起需重新创建窗口"
                    } else {
                        "低内存模式生效后可用。隐藏 6 秒后退出界面进程，保留托盘与快捷键"
                    },
                ))
                .child(standby),
        )
        .child(t.rule())
        .child(if s.low_memory && !s.prefs.manual {
            anim.line(0, 2, t)
                .child(desc(
                    t,
                    "搜索后释放索引",
                    "空闲 10 秒或隐藏 3 秒后释放，保留结果，下次搜索时恢复",
                ))
                .child(anim.toggle(t, 2, |s, _| {
                    s.prefs.release_search = !s.prefs.release_search;
                    s.save_settings(false);
                    s.search();
                }))
        } else {
            anim.line(0, 2, t)
                .child(desc(
                    t,
                    "后台释放索引",
                    if cfg!(feature = "native-index") {
                        "隐藏 60 秒后释放已缓存的 NTFS 索引，再次搜索需等待恢复"
                    } else {
                        "隐藏 60 秒后释放索引，再次搜索需等待恢复"
                    },
                ))
                .child(anim.toggle(t, 2, |s, _| {
                    s.prefs.unload_idle = !s.prefs.unload_idle;
                    s.save_settings(false);
                }))
        });
    resources::page(
        s,
        t,
        pane.child(group(t, anim, 0, "内存与释放策略（可修改设置）", policies)),
        anim,
    )
}
fn general(s: &Launcher, t: Theme, pane: El, anim: &animation::State) -> El {
    let mut options = t.surface().radius(10.);
    for (i, (name, hint)) in [
        ("开机自动启动 Possu", "登录后在后台启动"),
        (
            "在系统托盘显示图标",
            "左键打开搜索，右键管理索引、设置或退出",
        ),
        ("失焦时自动隐藏浮层", "切换到其他窗口时收起搜索面板"),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 0 && !possu_platform::login::is_supported() {
            options = options.child(
                anim.line(0, i, t)
                    .child(desc(t, name, "当前环境不可用"))
                    .child(indicator(t, false).opacity(0.5)),
            );
            continue;
        }
        if i > 0 {
            options = options.child(t.rule());
        }
        options = options.child(
            anim.line(0, i, t)
                .child(desc(t, name, hint))
                .child(anim.toggle(t, i, move |s, _| {
                    match i {
                        0 => {
                            match integration::set_login(!s.login) {
                                Ok(enabled) => s.login = enabled,
                                Err(_) => s.settings_error = "无法更改登录启动设置",
                            }
                            return;
                        }
                        1 => {
                            if !s.toggle_tray() {
                                return;
                            }
                        }
                        _ => s.prefs.hide_blur = !s.prefs.hide_blur,
                    }
                    s.save_settings(false);
                })),
        );
    }
    let privacy = t
        .surface()
        .child(
            anim.line(1, 0, t)
                .child(desc(
                    t,
                    "保留上次搜索词与分类",
                    "重新唤起启动器时恢复上一次输入的关键词与筛选标签",
                ))
                .child(anim.toggle(t, 3, |s, _| {
                    s.prefs.keep_query = !s.prefs.keep_query;
                    s.save_settings(false);
                })),
        )
        .child(t.rule())
        .child(
            anim.line(1, 1, t)
                .child(desc(
                    t,
                    "清除本地记录",
                    "仅清空当前搜索词与本次运行的置顶推荐，不影响索引数据与快捷键",
                ))
                .child(
                    row()
                        .key("clear-history")
                        .px(13.)
                        .h(32.)
                        .center()
                        .radius(7.)
                        .fill(rgb(0xef4444).alpha(0.06))
                        .border(1., rgb(0xef4444).alpha(0.25))
                        .hover(rgb(0xef4444).alpha(0.15))
                        .child(label(
                            "立即清除",
                            12.,
                            600.,
                            if t.dark { rgb(0xfca5a5) } else { rgb(0xdc2626) },
                        ))
                        .on_press(|s: &mut Launcher, _: &mut Tx| {
                            s.query.clear();
                            s.pinned.clear();
                            s.tab = 0;
                            s.search();
                        }),
                ),
        );
    pane.child(group(t, anim, 0, "启动与窗口行为", options))
        .child(group(t, anim, 1, "搜索记录与隐私", privacy))
        .child(habits::group_view(s, t, anim))
        .child(el().h(16.))
}
impl Launcher {
    pub(super) fn cancel_recording(&mut self) {
        if let Some(i) = self.recording.take() {
            if i >= DIRECT_START && self.prefs.keys[i].is_empty() {
                self.prefs.keys.remove(i);
                self.prefs.direct.remove(i - DIRECT_START);
            }
            self.settings_error = "";
        }
    }

    pub(super) fn record(&mut self, i: usize, tx: &mut Tx) {
        if self.recording != Some(i) {
            self.cancel_recording();
        }
        self.recording = Some(i);
        self.settings_error = match i {
            PIN_KEY => "按单键或组合键，Esc 取消。穿透期间会全局占用该键",
            2..=6 => "按单键或组合键，Esc 取消。单键会优先于搜索输入",
            _ => "按单键或组合键，Esc 取消。全局快捷键会占用其他应用的同名按键",
        };
        tx.focus("preferences", false);
    }
    pub(super) fn settings_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.settings == Some(0) && self.learning_key(event, tx) {
            return true;
        }
        let Some(i) = self.recording else {
            if event.key == Key::Escape {
                self.close_settings(tx);
                return true;
            }
            return false;
        };
        if event.key == Key::Escape {
            self.cancel_recording();
            return true;
        }
        let Some(key) = system::chord(event) else {
            return true;
        };
        if matches!(
            key.as_str(),
            "Ctrl+," | "Ctrl+0" | "Ctrl+1" | "Ctrl+2" | "Ctrl+3" | "Ctrl+4"
        ) || key == "F5"
            || ((2..7).contains(&i) && key == "Enter")
            || self
                .prefs
                .keys
                .iter()
                .enumerate()
                .any(|(j, k)| i != j && k == &key)
        {
            self.settings_error = "快捷键已被占用，请换一个按键或组合键";
            return true;
        }
        #[cfg(feature = "windows-integration")]
        if i == PIN_KEY {
            if self.prefs.keys[i] != key {
                if let Err(reason) = pin_shortcut::check(&key, !crate::visual()) {
                    self.settings_error = reason;
                    return true;
                }
                let old = std::mem::replace(&mut self.prefs.keys[i], key);
                if self.prefs.save().is_err() {
                    self.prefs.keys[i] = old;
                    self.settings_error = "保存失败，已保留原快捷键";
                    return true;
                }
                if !crate::visual() {
                    pin_shortcut::notify();
                }
            }
            self.cancel_recording();
            return true;
        }
        if !(2..7).contains(&i)
            && (self.prefs.keys[i] != key || !self.bindings.contains_key(&i))
            && let Err(error) = self.bind(i, &key)
        {
            self.settings_error = system::shortcut_reason(&error);
            return true;
        }
        self.prefs.keys[i] = key;
        self.recording = None;
        self.save_settings(false);
        true
    }
    pub(super) fn assign(&mut self, path: PathBuf, tx: &mut Tx) {
        self.cancel_recording();
        if let Some(i) = self.prefs.direct.iter().position(|p| p == &path) {
            self.record(i + DIRECT_START, tx);
            return;
        }
        self.prefs.direct.push(path);
        self.prefs.keys.push(String::new());
        self.record(self.prefs.keys.len() - 1, tx);
    }
}
fn binding(s: &Launcher, t: Theme, i: usize) -> El {
    let mut keys = row()
        .key(if i == 0 {
            "record-launcher".into()
        } else {
            format!("binding-{i}")
        })
        .border(1., t.line)
        .h(30.)
        .px(6.)
        .gap(4.)
        .center_y()
        .radius(6.)
        .hover(t.selected);
    if s.recording == Some(i) {
        keys = keys.child(label("●  正在录制", 13., 550., t.accent));
    } else if s.prefs.keys[i].is_empty() {
        keys = keys.child(t.small("未绑定"));
    } else {
        for (j, k) in s.prefs.keys[i].split('+').enumerate() {
            if j != 0 {
                keys = keys.child(t.small("+"));
            }
            keys = keys.child(t.key(k));
        }
    }
    let keys = keys.on_press(move |s: &mut Launcher, tx: &mut Tx| s.record(i, tx));
    if let Some(reason) = s.binding_errors.get(&i) {
        row()
            .center_y()
            .gap(5.)
            .child(t.small(*reason))
            .child(t.button("重试", move |s, _| s.retry_binding(i)))
            .child(keys)
    } else {
        keys
    }
}
fn shortcuts(s: &Launcher, t: Theme, pane: El, anim: &animation::State) -> El {
    let mut global = t.surface().radius(10.);
    for (i, (name, hint)) in [
        ("打开 Possu 启动器", "在任意界面唤起主搜索框"),
        ("直接打开剪贴板历史", "查看本次会话记录与系统命令"),
    ]
    .into_iter()
    .enumerate()
    {
        let item = anim
            .row(0, i, line(t))
            .h(62.)
            .child(desc(t, name, hint))
            .child(binding(s, t, i));
        if i > 0 {
            global = global.child(t.rule());
        }
        global = global.child(item);
    }
    #[cfg(feature = "screen-tools")]
    {
        let mut screenshot = anim
            .row(0, 2, line(t))
            .h(62.)
            .child(desc(t, "屏幕截图", "保留当前画面并打开 Possu 截图编辑器"))
            .child(binding(s, t, 7));
        if !s.prefs.keys[7].is_empty() {
            screenshot = screenshot.child(t.touch(&CLOSE, "删除绑定", |s, _| {
                s.cancel_recording();
                if let Some(id) = s.bindings.remove(&7) {
                    s.unregister(id);
                }
                s.binding_errors.remove(&7);
                s.prefs.keys[7].clear();
                s.save_settings(false);
            }));
        }
        global = global
            .child(t.rule())
            .child(screenshot)
            .child(t.rule())
            .child(
                anim.row(0, 3, line(t))
                    .h(62.)
                    .child(desc(
                        t,
                        "截图指针与贴图穿透",
                        "截图时显示或隐藏原指针，贴图时切换鼠标穿透",
                    ))
                    .child(binding(s, t, PIN_KEY)),
            );
    }
    global = global.child(t.rule()).child(
        anim.row(0, 4, line(t))
            .h(62.)
            .child(desc(
                t,
                "应用内文件预览",
                "在搜索结果中展开或收起右侧预览面板",
            ))
            .child(binding(s, t, 2)),
    );
    let mut actions = t.surface().radius(10.);
    for (i, (g, name)) in [
        (&FOLDER_OPEN, "打开所在文件夹"),
        (&CONTENT_COPY, "复制完整路径"),
        (&TERMINAL, "在终端中打开"),
        (&KEEP, "固定到置顶推荐"),
    ]
    .into_iter()
    .enumerate()
    {
        actions = actions.child(t.rule()).child(
            anim.line(1, i, t)
                .h(54.)
                .child(icon(g, 18.).color(t.sub))
                .child(t.body(name))
                .child(spacer())
                .child(binding(s, t, i + 3))
                .child(anim.toggle(t, i, move |s, _| {
                    s.prefs.disabled_keys[i] = !s.prefs.disabled_keys[i];
                    s.save_settings(false);
                })),
        );
    }
    let mut direct = t.surface().radius(10.);
    for (i, path) in s.prefs.direct.iter().enumerate() {
        direct = direct.child(t.rule()).child(
            anim.line(2, i, t)
                .child(symbol(&APPS, t))
                .child(desc(
                    t,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    &path.display().to_string(),
                ))
                .child(binding(s, t, i + DIRECT_START))
                .child(t.touch(&CLOSE, "删除绑定", move |s, _| {
                    if s.recording == Some(i + DIRECT_START)
                        && s.prefs.keys[i + DIRECT_START].is_empty()
                    {
                        s.cancel_recording();
                        return;
                    }
                    s.cancel_recording();
                    let last = s.prefs.keys.len() - 1;
                    s.binding_errors.remove(&(i + DIRECT_START));
                    if let Some(reason) = s.binding_errors.remove(&last) {
                        s.binding_errors.insert(i + DIRECT_START, reason);
                    }
                    if let Some(id) = s.bindings.remove(&(i + DIRECT_START)) {
                        s.unregister(id);
                    }
                    if let Some(id) = s.bindings.remove(&last) {
                        s.bindings.insert(i + DIRECT_START, id);
                    }
                    s.prefs.keys.swap_remove(i + DIRECT_START);
                    s.prefs.direct.swap_remove(i);
                    s.save_settings(false);
                })),
        );
    }
    let direct = direct.child(t.rule()).child(
        anim.row(2, s.prefs.direct.len(), row())
            .w_full()
            .h(48.)
            .center()
            .child(t.button("＋ 添加应用", |_, tx| {
                tx.open_file(|s: &mut Launcher, r, tx| {
                    if let Ok(Some(p)) = r {
                        s.assign(p, tx)
                    }
                })
            }))
            .child(t.button("＋ 添加文件夹", |_, tx| {
                tx.open_folder(|s: &mut Launcher, r, tx| {
                    if let Ok(Some(p)) = r {
                        s.assign(p, tx)
                    }
                })
            })),
    );
    pane.child(group(t, anim, 0, "全局与应用内热键", global))
        .child(group(
            t,
            anim,
            1,
            "选中结果快捷操作（可改键与启停）",
            actions,
        ))
        .child(group(
            t,
            anim,
            2,
            "直达热键（一键打开指定应用或文件夹）",
            direct,
        ))
}
fn nav_button(t: Theme, name: &str, f: impl Fn(&mut Launcher, &mut Tx) + 'static) -> El {
    row()
        .h(28.)
        .px(10.)
        .center()
        .radius(7.)
        .fill(t.panel)
        .border(1., t.line)
        .hover(t.selected)
        .child(label(name, 12., 550., t.ink))
        .on_press(f)
}
// The slide layer and the scroll pane must share the same logical width.
const SIDEBAR: f32 = 216.;
const NAV_PAD: f32 = 12.;
const NAV_TOP: f32 = 16.;
const NAV_HEIGHT: f32 = 40.;
const NAV_GAP: f32 = 6.;
const NAV_RADIUS: f32 = 8.;
const NAV_ICON: f32 = 16.;
const BAR_HEIGHT: f32 = 44.;
const PANE_PAD: f32 = 26.;
const PANE_WIDTH: f32 = 1024. - SIDEBAR - 2. * PANE_PAD;
const THEME_WIDTH: f32 = (PANE_WIDTH - 2. * 14. - 2. * 10.) / 3.;
const NAV: [(usize, &Icon); 5] = [
    (0, &TUNE),
    (3, &PALETTE),
    (1, &DATABASE),
    (2, &KEYBOARD),
    (4, &SPEED),
];
pub(super) fn view(s: &Launcher, section: usize, t: Theme, anim: &mut animation::State) -> El {
    let bar = row()
        .w_full()
        .h(BAR_HEIGHT)
        .px(14.)
        .gap(10.)
        .center_y()
        .fill(t.panel)
        .child(
            row()
                .grow(1.)
                .h_full()
                .center_y()
                .gap(10.)
                .window_drag()
                .child(logo(22.))
                .child(label("Possu 偏好设置", 14., 650., t.ink))
                .child(el().w(1.).h(16.).fill(t.line))
                .child(t.small(if cfg!(feature = "windows-integration") {
                    "Windows 桌面搜索启动器"
                } else {
                    "桌面搜索启动器"
                })),
        )
        .child(
            nav_button(t, "← 返回搜索", |s, tx| {
                s.clear_clips();
                s.close_settings(tx)
            })
            .key("return-search"),
        )
        .child(
            nav_button(t, "剪贴板", |s, tx| {
                if s.clips.active {
                    s.close_settings(tx)
                } else {
                    s.open_clips(tx)
                }
            })
            .key("open-clipboard"),
        )
        .child(t.touch(&CLOSE, "关闭设置", Launcher::close_settings));
    let titles = [
        "常规与隐私",
        "索引与范围",
        "快捷键",
        "外观与显示",
        "性能与资源",
    ];
    let mut tabs = col().w_full().gap(NAV_GAP).child(anim.indicator(t));
    for (i, g) in NAV {
        let active = section == i;
        let (color, scale, alpha) = anim.nav_icon(i, t);
        tabs = tabs.child(
            row()
                .w_full()
                .key(format!("section-{i}"))
                .h(NAV_HEIGHT)
                .radius(NAV_RADIUS)
                .fill(anim.nav_hover(i, t))
                .px(12.)
                .gap(10.)
                .center_y()
                .child(
                    el().size(NAV_ICON, NAV_ICON)
                        .opacity(alpha)
                        .transform(
                            scale,
                            NAV_ICON * 0.5 * (1. - scale),
                            NAV_ICON * 0.5 * (1. - scale),
                        )
                        .child(icon(g, NAV_ICON).color(color)),
                )
                .child(label(
                    titles[i],
                    13.5,
                    if active { 600. } else { 500. },
                    color,
                ))
                .on_press(move |s: &mut Launcher, tx: &mut Tx| {
                    if s.settings != Some(i) {
                        s.enter_settings(i, tx);
                    }
                }),
        );
    }
    let nav = col()
        .w(SIDEBAR - 1.)
        .h_full()
        .px(NAV_PAD)
        .fill(if t.dark { t.panel } else { rgb(0xf1f4f8) })
        .child(el().h(NAV_TOP - 1.))
        .child(tabs);
    let nav = nav
        .child(spacer())
        .child(t.rule())
        .child(el().h(12.))
        .child(
            row()
                .w_full()
                .h(28.)
                .px(10.)
                .center_y()
                .gap(7.)
                .fill(t.panel)
                .border(1., t.line)
                .radius(7.)
                .child(el().size(7., 7.).radius(4.).fill(if s.loading {
                    t.accent
                } else {
                    rgb(0x16a34a)
                }))
                .child(t.small(if s.loading {
                    "索引更新中"
                } else if s.index_asleep {
                    "索引已释放"
                } else {
                    "本地引擎就绪"
                })),
        )
        .child(el().h(8.))
        .child(
            row()
                .w_full()
                .h(13.)
                .center_y()
                .px(2.)
                .child(label(
                    format!("版本 v{}", possu_core::resources::version()),
                    11.,
                    400.,
                    t.sub,
                ))
                .child(spacer())
                .child(
                    row()
                        .key("font-license")
                        .child(label("HarmonyOS Sans 许可", 11., 500., t.accent))
                        .on_press(show_font_license),
                ),
        )
        .child(el().h(14.));
    let title = titles[section];
    let hint = [
        "管理启动集成、窗口唤起行为与本地搜索记录清理",
        if cfg!(any(
            feature = "windows-integration",
            feature = "native-index"
        )) {
            "管理本地磁盘扫描方式、自定义目录与排除规则"
        } else {
            "管理常用目录、自定义目录与排除规则"
        },
        "点击键帽后按单键或组合键，按 Esc 取消录制，支持冲突检测",
        "统一配置主题色彩、列表密度与动效偏好",
        "集中管理内存策略、待机释放规则与只读实时资源统计",
    ][section];
    let mut header = row().w_full().gap(10.).center_y().window_drag().child(
        col()
            .grow(1.)
            .gap(3.)
            .child(label(title, 18., 650., t.ink))
            .child(label(
                if s.settings_error.is_empty() {
                    hint
                } else {
                    s.settings_error
                },
                13.,
                400.,
                if s.settings_error.is_empty() {
                    t.sub
                } else {
                    t.accent
                },
            )),
    );
    if matches!(section, 0 | 1) {
        header = header.child(
            nav_button(
                t,
                if section == 0 {
                    "内存与待机策略 →"
                } else {
                    "查看索引缓存与释放策略 →"
                },
                |s, tx| s.enter_settings(4, tx),
            )
            .key("memory-link"),
        );
        if section == 1 {
            header = header.child(
                row()
                    .h(36.)
                    .px(14.)
                    .center_y()
                    .radius(7.)
                    .gap(6.)
                    .fill(rgb(brand::BRAND))
                    .hover(rgb(brand::BRAND_HOVER))
                    .child(icon(&REFRESH, 17.).color(rgb(brand::ON_BRAND)))
                    .child(label("立即重建索引", 13., 550., rgb(brand::ON_BRAND)))
                    .on_press(|s: &mut Launcher, _: &mut Tx| s.refresh()),
            );
        }
    }
    let pane = col()
        .w_full()
        .key(format!("prefs-{section}"))
        .grow(1.)
        .gap(18.)
        .scroll();
    let content = match section {
        0 => general(s, t, pane, anim),
        1 => index_page(s, t, pane, anim),
        2 => shortcuts(s, t, pane, anim),
        4 => performance(s, t, pane, anim),
        _ => appearance(s, t, anim, pane),
    };
    col()
        .key("preferences")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(bar)
        .child(t.rule())
        .child(
            row()
                .w_full()
                .grow(1.)
                .child(nav)
                .child(el().w(1.).h_full().fill(t.line))
                .child(
                    col()
                        .grow(1.)
                        .h_full()
                        .px(PANE_PAD)
                        .gap(18.)
                        .child(el().h(3.))
                        .child(anim.header(header))
                        .child(anim.content(content, t)),
                ),
        )
}

#[test]
#[cfg(feature = "windows-integration")]
fn pin_shortcut_preserves_direct_bindings() {
    let mut prefs = Preferences::decode(Profile::legacy(
        "key=7|Ctrl+Alt+S\ndirect=F7|C:/Demo.exe\ndirect=F8|C:/Files",
    ));
    assert_eq!(prefs.keys[PIN_KEY], pin_shortcut::DEFAULT);
    assert_eq!(prefs.keys[DIRECT_START..], ["F7", "F8"]);
    #[cfg(feature = "screen-tools")]
    assert_eq!(prefs.global_keys().collect::<Vec<_>>(), [0, 1, 7, 9, 10]);
    #[cfg(not(feature = "screen-tools"))]
    assert_eq!(prefs.global_keys().collect::<Vec<_>>(), [0, 1, 9, 10]);
    prefs.keys[7] = "9".into();
    for key in ["K", "`"] {
        prefs.keys[PIN_KEY] = key.into();
        let saved = Preferences::decode(prefs.encode());
        assert_eq!(saved.keys, prefs.keys);
        assert_eq!(saved.direct, prefs.direct);
    }
}

#[test]
fn sqlite_preferences_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let text = "theme=2\nkeep=true\nhide=true\ntray=false\ncompact=true\nlow_memory=true\nlearning=paused\nauto_clipboard=true\nmanual=true\nstandby=false\nrelease_search=false\nunload_idle=true\nkey=0|\noff=2\nkey=7|Alt+S\nkey=8|Ctrl+F9\ndirect=F6|D:/目录\nextra=D:/A\ndisabled=D:/B\nrule=*.log\n";
    fs::write(root.join("preferences.txt"), text).unwrap();
    let mut prefs = Preferences::decode(Profile::load(root).unwrap());
    assert!(prefs.keep_query && prefs.compact && prefs.low_memory && prefs.hide_blur);
    assert!(prefs.disabled_keys[2] && prefs.unload_idle && prefs.auto_clipboard && prefs.manual);
    assert!(!prefs.standby && !prefs.release_search && !prefs.tray);
    assert_eq!(prefs.learning, learning::Mode::Paused);
    assert_eq!(prefs.keys[0], "");
    assert_eq!(prefs.keys[7], "Alt+S");
    assert_eq!(prefs.keys[PIN_KEY], "Ctrl+F9");
    assert_eq!(prefs.keys[DIRECT_START], "F6");
    prefs.theme = 1;
    prefs.keys[PIN_KEY] = "Ctrl+F8".into();
    prefs.encode().save(root).unwrap();
    let saved = Preferences::decode(Profile::load(root).unwrap());
    assert_eq!(saved.encode(), prefs.encode());
    assert_eq!(
        possu_core::preferences::shortcut(root, PIN_KEY)
            .unwrap()
            .unwrap(),
        "Ctrl+F8"
    );
    assert_eq!(
        fs::read_to_string(root.join("preferences.txt")).unwrap(),
        text
    );
}
