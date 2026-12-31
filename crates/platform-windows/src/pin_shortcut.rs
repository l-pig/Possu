//! Shared by the settings recorder and standalone pin processes.
#![forbid(unsafe_code)]
use global_hotkey::hotkey::Modifiers;
use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};

pub const INDEX: usize = 8;
pub const DEFAULT: &str = "Ctrl+Shift+T";

#[derive(Debug, PartialEq)]
pub(crate) struct Shortcut {
    pub label: String,
    key: HotKey,
}
fn parse(label: &str) -> Option<Shortcut> {
    let mut parts = label.split('+');
    let key = parts.next_back()?;
    let mut mods = Modifiers::empty();
    for part in parts {
        let flag = match part {
            "Ctrl" => Modifiers::CONTROL,
            "Alt" => Modifiers::ALT,
            "Shift" => Modifiers::SHIFT,
            "Win" => Modifiers::META,
            _ => return None,
        };
        if mods.contains(flag) {
            return None;
        }
        mods |= flag;
    }
    if !matches!(key, "Enter" | "Tab" | "Space" | "`")
        && !(key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric())
        && !key
            .strip_prefix('F')
            .and_then(|s| s.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n))
    {
        return None;
    }
    let code = key.parse::<HotKey>().ok()?.key;
    Some(Shortcut {
        label: label.into(),
        key: HotKey::new(Some(mods), code),
    })
}
/// Each pin is a standalone process. The manager owns its hidden event
/// window and releases the combination on the registering thread.
pub(crate) struct Binding {
    manager: GlobalHotKeyManager,
    key: HotKey,
}
impl Binding {
    pub fn register(chord: &Shortcut) -> Option<Self> {
        let key = chord.key;
        let manager = GlobalHotKeyManager::new().ok()?;
        manager.register(key).ok()?;
        Some(Self { manager, key })
    }
    #[cfg(feature = "capture")]
    pub fn pressed(&self) -> bool {
        use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
        let mut pressed = false;
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            pressed |= event.id == self.key.id() && event.state == HotKeyState::Pressed;
        }
        pressed
    }
}
impl Drop for Binding {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.key);
    }
}
pub fn check(label: &str, probe: bool) -> Result<(), &'static str> {
    let chord = parse(label).ok_or("请使用字母、数字、功能键、反引号（`）、空格、Tab 或 Enter")?;
    if probe && Binding::register(&chord).is_none() {
        return Err("快捷键已被占用，请换一个按键或组合键");
    }
    Ok(())
}

pub fn notify() {
    crate::pins::reload();
}

#[cfg(feature = "capture")]
impl Shortcut {
    pub fn load() -> Self {
        crate::paths::config_dir()
            .and_then(|root| {
                possu_core::preferences::shortcut(&root, INDEX)
                    .ok()
                    .flatten()
            })
            .as_deref()
            .and_then(parse)
            .unwrap_or_else(|| parse(DEFAULT).unwrap())
    }
    #[cfg(test)]
    pub(crate) fn from_preferences(data: &str) -> Self {
        possu_core::preferences::Profile::legacy(data).keys[INDEX]
            .as_deref()
            .and_then(parse)
            .unwrap_or_else(|| parse(DEFAULT).unwrap())
    }

    pub fn matches(
        &self,
        key: possu_capture::overlay::KeyCode,
        m: possu_capture::overlay::ModifiersState,
    ) -> bool {
        use global_hotkey::hotkey::Code;
        use possu_capture::overlay::KeyCode;
        macro_rules! convert {
            ($($k:ident),*) => {
                match key {
                    $(KeyCode::$k => Code::$k,)*
                    KeyCode::NumpadEnter => Code::Enter,
                    _ => return false,
                }
            }
        }
        let code = convert!(
            KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN,
            KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1,
            Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, F1, F2, F3, F4, F5, F6,
            F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24,
            Backquote, Space, Enter, Tab
        );
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::CONTROL, m.control_key());
        mods.set(Modifiers::SHIFT, m.shift_key());
        mods.set(Modifiers::ALT, m.alt_key());
        mods.set(Modifiers::META, m.super_key());
        self.key.matches(mods, code)
    }
}

#[cfg(all(test, feature = "capture"))]
#[test]
fn pin_keys() {
    assert_eq!(
        Shortcut::from_preferences("key=7|Ctrl+Alt+S\ndirect=F6|a").label,
        DEFAULT
    );
    let custom = Shortcut::from_preferences("key=8|Ctrl+Alt+F9\r\ndirect=F7|a");

    use possu_capture::overlay::{KeyCode, ModifiersState as M};
    assert!(custom.matches(KeyCode::F9, M::CONTROL | M::ALT));
    assert!(!custom.matches(KeyCode::F9, M::CONTROL));
    assert!(parse("K").unwrap().matches(KeyCode::KeyK, M::empty()));
    assert!(
        parse("Ctrl+Alt+`")
            .unwrap()
            .matches(KeyCode::Backquote, M::CONTROL | M::ALT)
    );
    for key in [
        "T",
        "7",
        "Shift+T",
        "Space",
        "Enter",
        "Tab",
        "Alt+Space",
        "Win+Shift+4",
        "Ctrl+Enter",
        "F6",
        "Ctrl+Tab",
        "Ctrl+Shift+T",
    ] {
        assert!(parse(key).is_some())
    }
    for key in ["", "Ctrl+", "Ctrl", "Shift", "F25", "Ctrl+Ctrl+T"] {
        assert!(parse(key).is_none())
    }
}
