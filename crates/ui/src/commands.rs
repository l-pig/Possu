pub(crate) fn screenshot_query(text: &str) -> bool {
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
pub(crate) enum Command {
    Screenshot,
    Recordings,
    Clipboard,
    Sampler,
    Ruler,
}

pub(crate) fn matching(text: &str) -> &'static [Command] {
    use Command::*;
    if [
        "录屏历史",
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
    assert_eq!(matching("录屏历史"), &[Command::Recordings]);
    assert!(matching("录屏.mp4").is_empty());
}

#[test]
fn ruler_command_is_exact() {
    for query in ["测距", "屏幕测距", " Ruler ", "Measure"] {
        assert_eq!(matching(query), &[Command::Ruler]);
    }
    assert!(matching("测距.png").is_empty());
}
