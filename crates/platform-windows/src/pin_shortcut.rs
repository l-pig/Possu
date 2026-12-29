//! Shared by the settings recorder and standalone pin processes.
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const INDEX: usize = 8;
pub const DEFAULT: &str = "Ctrl+Shift+T";
pub(crate) const RELOAD: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 73;

#[derive(Debug, PartialEq)]
pub(crate) struct Shortcut {
    pub label: String,
    pub mods: u32,
    pub vk: u16,
}

fn parse(label: &str) -> Option<Shortcut> {
    let mut parts = label.split('+');
    let key = parts.next_back()?;
    let mut mods = 0;
    for part in parts {
        let flag = match part {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            "Win" => MOD_WIN,
            _ => return None,
        };
        if mods & flag != 0 {
            return None;
        }
        mods |= flag;
    }
    let vk = match key {
        "Enter" => VK_RETURN,
        "Tab" => VK_TAB,
        "Space" => VK_SPACE,
        "`" => VK_OEM_3,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            key.as_bytes()[0].to_ascii_uppercase() as u16
        }
        _ => {
            let n = key.strip_prefix('F')?.parse::<u16>().ok()?;
            if !(1..=24).contains(&n) {
                return None;
            }
            VK_F1 + n - 1
        }
    };
    Some(Shortcut {
        label: label.into(),
        mods,
        vk,
    })
}

pub fn check(label: &str, probe: bool) -> Result<(), &'static str> {
    let chord = parse(label).ok_or("请使用字母、数字、功能键、反引号（`）、空格、Tab 或 Enter")?;
    if probe {
        // A thread hotkey with its own id cannot replace a window's binding.
        unsafe {
            let thread = std::ptr::null_mut();
            const PROBE: i32 = 0x5053;
            if RegisterHotKey(thread, PROBE, chord.mods | MOD_NOREPEAT, chord.vk.into()) == 0 {
                return Err("快捷键已被占用，请换一个按键或组合键");
            }
            UnregisterHotKey(thread, PROBE);
        }
    }
    Ok(())
}

pub fn notify() {
    unsafe {
        for hwnd in crate::pins::windows() {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, RELOAD, 0, 0);
        }
    }
}

#[cfg(feature = "capture")]
impl Shortcut {
    pub fn load() -> Self {
        let data = std::env::var_os("LOCALAPPDATA")
            .and_then(|root| {
                std::fs::read_to_string(
                    std::path::PathBuf::from(root)
                        .join("Possu")
                        .join("preferences.txt"),
                )
                .ok()
            })
            .unwrap_or_default();
        Self::from_preferences(&data)
    }
    pub(crate) fn from_preferences(data: &str) -> Self {
        let prefix = format!("key={INDEX}|");
        data.lines()
            .filter_map(|line| line.strip_prefix(&prefix))
            .next_back()
            .and_then(parse)
            .unwrap_or_else(|| parse(DEFAULT).unwrap())
    }
    pub fn matches(&self, vk: u16) -> bool {
        let down = |key: u16| unsafe { GetKeyState(key.into()) < 0 };
        let mut mods = 0;
        if down(VK_CONTROL) {
            mods |= MOD_CONTROL
        }
        if down(VK_MENU) {
            mods |= MOD_ALT
        }
        if down(VK_SHIFT) {
            mods |= MOD_SHIFT
        }
        if down(VK_LWIN) || down(VK_RWIN) {
            mods |= MOD_WIN
        }
        self.vk == vk && self.mods == mods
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
    assert_eq!((custom.mods, custom.vk), (MOD_CONTROL | MOD_ALT, VK_F9));
    let single = Shortcut::from_preferences("key=8|K");
    assert_eq!((single.mods, single.vk), (0, VK_K));
    let grave = Shortcut::from_preferences("key=8|`\r\n");
    assert_eq!((grave.mods, grave.vk), (0, VK_OEM_3));
    let chord = parse("Ctrl+Alt+`").unwrap();
    assert_eq!((chord.mods, chord.vk), (MOD_CONTROL | MOD_ALT, VK_OEM_3));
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
