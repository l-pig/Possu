//! Shared desktop services for the main window and lightweight standby.
use cpui::{Bitmap, Shortcut, Waker};
use cpui_desktop::{Error, Tray, TrayEvent, TrayItem, TrayMenu};
pub use possu_platform::login::{login_enabled, set_login};
use std::collections::HashMap;
use std::sync::mpsc;
pub fn icon() -> Bitmap {
    Bitmap::from_rgba(32, 32, possu_core::asset!("assets/tray.rgba").to_vec()).unwrap()
}
#[cfg(feature = "screen-tools")]
const TRAY_TOOLS: &[(crate::commands::Command, &str)] = &[
    (crate::commands::Command::Screenshot, "屏幕截图"),
    (crate::commands::Command::Recordings, "录屏历史"),
];

#[cfg(feature = "screen-tools")]
fn tray_tool(id: &str) -> Option<crate::commands::Command> {
    TRAY_TOOLS
        .iter()
        .find_map(|&(tool, _)| (tool.id() == id).then_some(tool))
}

pub fn tray(waker: Waker) -> Result<Tray, Error> {
    let t = Tray::new("com.possu.launcher", &icon())?;
    t.wake_with(waker);
    t.set_tooltip("Possu · 点击打开搜索");
    let menu = TrayMenu::new()
        .item(TrayItem::new("open", "打开 Possu"))
        .separator();
    #[cfg(feature = "screen-tools")]
    let menu = TRAY_TOOLS
        .iter()
        .fold(menu, |menu, &(tool, label)| {
            menu.item(TrayItem::new(tool.id(), label))
        })
        .item(TrayItem::new("pins", "置顶贴图管理"));
    t.set_menu(
        &menu
            .item(TrayItem::new("settings", "偏好设置"))
            .item(TrayItem::new("index", "索引与范围"))
            .separator()
            .item(TrayItem::new("quit", "退出")),
    );
    Ok(t)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Search,
    Command(crate::commands::Command),
    Settings,
    Index,
    Quit,
    Direct(usize),
}
pub fn actions(
    keys: Option<&Keys>,
    bindings: &HashMap<usize, Shortcut>,
    tray: Option<&Tray>,
) -> Vec<Action> {
    let mut result = Vec::new();
    if let Some(keys) = keys {
        let events = keys.rx.try_iter();
        for key in events {
            if let Some((&i, _)) = bindings.iter().find(|(_, v)| **v == key) {
                result.push(match i {
                    0 => Action::Search,
                    1 => Action::Command(crate::commands::Command::Clipboard),
                    7 => Action::Command(crate::commands::Command::Screenshot),
                    n if n >= super::settings::DIRECT_START => {
                        Action::Direct(n - super::settings::DIRECT_START)
                    }
                    _ => continue,
                });
            }
        }
    }
    if let Some(tray) = tray {
        for event in tray.events() {
            result.push(match event {
                TrayEvent::Clicked => Action::Search,
                TrayEvent::Menu(id) => match id.as_str() {
                    "open" => Action::Search,
                    #[cfg(feature = "screen-tools")]
                    id if let Some(tool) = tray_tool(id) => Action::Command(tool),
                    #[cfg(feature = "windows-integration")]
                    "pins" => {
                        possu_platform::manage_pins();
                        continue;
                    }
                    "settings" => Action::Settings,
                    "index" => Action::Index,
                    "quit" => Action::Quit,
                    _ => continue,
                },
                _ => continue,
            });
        }
    }
    result
}

// Keep one registration backend per event loop. CPUI maps Cmd to Ctrl on
// Windows, so use the same global-hotkey backend as the pin processes there.
pub struct Keys {
    bindings: HashMap<Shortcut, possu_platform::hotkey::Binding>,
    tx: mpsc::Sender<Shortcut>,
    rx: mpsc::Receiver<Shortcut>,
    wake: Waker,
}
fn parse(key: &str) -> Result<Shortcut, Error> {
    // CPUI uses '-' between components and calls the platform modifier cmd.
    let mut parts = key.rsplitn(2, '+');
    let tail = parts.next().unwrap_or_default();
    let mut shortcut = Shortcut::parse(tail).ok_or(Error::Unsupported)?;
    if let Some(mods) = parts.next() {
        for m in mods.split('+') {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" => shortcut.mods.ctrl = true,
                "shift" => shortcut.mods.shift = true,
                "alt" => shortcut.mods.alt = true,
                "win" | "cmd" | "super" => shortcut.mods.cmd = true,
                _ => return Err(Error::Unsupported),
            }
        }
    }
    Ok(shortcut)
}
impl Keys {
    pub fn new(wake: Waker) -> Result<Self, Error> {
        let (tx, rx) = mpsc::channel();
        Ok(Self {
            bindings: HashMap::new(),
            tx,
            rx,
            wake,
        })
    }
    pub fn register(&mut self, key: &str) -> Result<Shortcut, Error> {
        let shortcut = parse(key)?;
        if self.bindings.contains_key(&shortcut) {
            return Err(Error::Taken);
        }
        let out = self.tx.clone();
        let wake = self.wake.clone();
        let binding = possu_platform::hotkey::Binding::register(key, move || {
            if out.send(shortcut).is_ok() {
                wake.wake();
            }
        })
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidInput => Error::Unsupported,
            _ => Error::Unavailable(e.to_string()),
        })?
        .ok_or(Error::Taken)?;
        self.bindings.insert(shortcut, binding);
        Ok(shortcut)
    }
    pub fn unregister(&mut self, key: Shortcut) {
        self.bindings.remove(&key);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "screen-tools")]
    #[test]
    fn tray_recordings_open_history() {
        use crate::commands::Command;
        let command = tray_tool("possu.recordings").unwrap();
        assert_eq!(command, Command::Recordings);
        assert_eq!(
            possu_platform::screens::resolve(command)
                .unwrap()
                .command
                .argument(),
            Some("--possu-recordings")
        );
        assert_eq!(tray_tool("possu.screenshot"), Some(Command::Screenshot));
        assert_eq!(tray_tool("pins"), None);
    }

    #[test]
    #[ignore = "briefly registers single keys on the Windows desktop"]
    #[cfg(feature = "windows-integration")]
    fn single_key_registration() {
        let mut keys = Keys::new(Waker::new(|| {})).unwrap();
        for label in [
            "K",
            "7",
            "`",
            "Ctrl+Alt+Shift+F10",
            "Ctrl+Alt+Shift+Win+F10",
        ] {
            let key = keys.register(label).unwrap();
            let conflict = possu_platform::pin_shortcut::check(label, true);
            keys.unregister(key);
            assert!(conflict.is_err());
            assert!(possu_platform::pin_shortcut::check(label, true).is_ok());
        }
    }

    #[test]
    fn saved_chords() {
        for (saved, cpui) in [
            ("Alt+Space", "alt-space"),
            ("Ctrl+Shift+V", "ctrl-shift-v"),
            ("Ctrl+Alt+A", "ctrl-alt-a"),
            ("F6", "f6"),
            ("K", "k"),
            ("9", "9"),
            ("`", "`"),
            ("Ctrl+-", "ctrl--"),
        ] {
            assert_eq!(parse(saved).unwrap(), Shortcut::parse(cpui).unwrap());
        }
        assert!(parse("Win+Shift+K").unwrap().mods.cmd);
        assert!(parse("bogus+K").is_err());
    }
}
