pub fn screenshot_query(text: &str) -> bool {
    let text = text.trim();
    ["截图", "截屏", "屏幕截图", "ss", "snip", "screenshot"]
        .iter()
        .any(|alias| text.eq_ignore_ascii_case(alias))
}

#[test]
fn screenshot_aliases_are_exact() {
    for q in ["截图", "截屏", "屏幕截图", " SS ", "Snip", "Screenshot"] {
        assert!(screenshot_query(q));
    }
    for q in ["", "s", "class", "截图.png", "snipping"] {
        assert!(!screenshot_query(q));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Screenshot,
    Recordings,
    Clipboard,
    Sampler,
    Ruler,
}

pub fn matching(text: &str) -> &'static [Command] {
    use Command::*;
    if [
        "录屏历史",
        "录屏历史与预览",
        "录屏预览",
        "录屏记录",
        "录屏",
        "recordings",
        "screen recordings",
    ]
    .iter()
    .any(|q| text.trim().eq_ignore_ascii_case(q))
    {
        &[Recordings]
    } else if screenshot_query(text) {
        &[Screenshot, Clipboard]
    } else if [
        "取色",
        "取色器",
        "屏幕取色",
        "屏幕取色器",
        "吸管",
        "colorpicker",
        "color picker",
        "eyedropper",
        "pick color",
        "qsq",
    ]
    .iter()
    .any(|alias| text.trim().eq_ignore_ascii_case(alias))
    {
        &[Sampler]
    } else if [
        "测距",
        "测量",
        "屏幕测距",
        "像素测距",
        "量尺",
        "标尺",
        "尺子",
        "ruler",
        "measure",
        "distance",
        "cj",
    ]
    .iter()
    .any(|alias| text.trim().eq_ignore_ascii_case(alias))
    {
        &[Ruler]
    } else {
        &[]
    }
}

#[test]
fn sampler_is_a_direct_command() {
    use Command::*;
    for q in ["取色", "取色器", "吸管", " Color Picker ", "Eyedropper"] {
        assert_eq!(matching(q), &[Sampler]);
    }
    assert!(matching("取色器.png").is_empty());
    assert_eq!(matching("ss"), &[Screenshot, Clipboard]);
}

#[test]
fn recording_history_is_a_direct_command() {
    for query in [
        "录屏历史",
        " 录屏历史与预览 ",
        "录屏预览",
        "录屏",
        "录屏记录",
        "Recordings",
    ] {
        assert_eq!(matching(query), &[Command::Recordings]);
    }
    assert!(matching("录屏历史与预览.mp4").is_empty());
    assert!(matching("录屏.mp4").is_empty());
}

#[test]
fn ruler_command_is_exact() {
    for query in ["测距", "屏幕测距", " Ruler ", "Measure"] {
        assert_eq!(matching(query), &[Command::Ruler]);
    }
    assert!(matching("测距.png").is_empty());
}

/// Stable identity shared by search, global shortcuts, tray and standby.
/// Only screen tools have a standalone process entry point.
impl Command {
    pub const ALL: [Self; 5] = [
        Self::Screenshot,
        Self::Recordings,
        Self::Clipboard,
        Self::Sampler,
        Self::Ruler,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Screenshot => "possu.screenshot",
            Self::Recordings => "possu.recordings",
            Self::Clipboard => "possu.clipboard",
            Self::Sampler => "possu.sampler",
            Self::Ruler => "possu.ruler",
        }
    }
    pub fn argument(self) -> Option<&'static str> {
        match self {
            Self::Screenshot => Some("--possu-capture"),
            Self::Recordings => Some("--possu-recordings"),
            Self::Sampler => Some("--possu-sampler"),
            Self::Ruler => Some("--possu-ruler"),
            Self::Clipboard => None,
        }
    }

    pub fn from_argument(arg: &std::ffi::OsStr) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.argument().is_some_and(|flag| flag == arg))
    }
}

#[test]
fn command_ids_and_tool_arguments_are_unique() {
    let mut ids = std::collections::HashSet::new();
    for command in Command::ALL {
        assert!(ids.insert(command.id()));
        if let Some(arg) = command.argument() {
            assert_eq!(Command::from_argument(arg.as_ref()), Some(command));
        }
    }
    for arg in ["", "--background", "--possu-standby", "--possu-runas"] {
        assert_eq!(Command::from_argument(arg.as_ref()), None);
    }
}
