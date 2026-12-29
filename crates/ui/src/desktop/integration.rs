//! Shared desktop services for the main window and lightweight standby.
use cpui::{Bitmap, Shortcut, Waker};
use cpui_desktop::{Error, Event, GlobalShortcuts, Tray, TrayEvent, TrayItem, TrayMenu};
pub use possu_platform::login::{login_enabled, set_login};
use std::{collections::HashMap, sync::mpsc};
pub fn icon() -> Bitmap {
    Bitmap::from_rgba(
        32,
        32,
        include_bytes!("../../../../assets/tray.rgba").to_vec(),
    )
    .unwrap()
}
pub fn tray(waker: Waker) -> Result<Tray, Error> {
    let t = Tray::new("com.possu.launcher", &icon())?;
    t.wake_with(waker);
    t.set_tooltip("Possu · 点击打开搜索");
    t.set_menu(
        &TrayMenu::new()
            .item(TrayItem::new("open", "打开 Possu"))
            .separator()
            .item(TrayItem::new("screenshot", "屏幕截图"))
            .item(TrayItem::new("pins", "置顶贴图管理"))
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
    Clipboard,
    Screenshot,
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
        let events = keys
            .global
            .events()
            .filter_map(|event| match event {
                Event::Pressed(key) => Some(key),
                _ => None,
            })
            .chain(keys.win_rx.try_iter());
        for key in events {
            if let Some((&i, _)) = bindings.iter().find(|(_, v)| **v == key) {
                result.push(match i {
                    0 => Action::Search,
                    1 => Action::Clipboard,
                    7 => Action::Screenshot,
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
                    "screenshot" => Action::Screenshot,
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

pub struct Keys {
    global: GlobalShortcuts,
    windows: HashMap<Shortcut, WinKey>,
    win_tx: mpsc::Sender<Shortcut>,
    win_rx: mpsc::Receiver<Shortcut>,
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
                "win" => shortcut.mods.cmd = true,
                _ => return Err(Error::Unsupported),
            }
        }
    }
    Ok(shortcut)
}
impl Keys {
    pub fn new(wake: Waker) -> Result<Self, Error> {
        let global = GlobalShortcuts::new("com.possu.launcher")?;
        global.wake_with(wake.clone());
        let (win_tx, win_rx) = mpsc::channel();
        Ok(Self {
            global,
            windows: HashMap::new(),
            win_tx,
            win_rx,
            wake,
        })
    }
    pub fn register(&mut self, key: &str) -> Result<Shortcut, Error> {
        let shortcut = parse(key)?;
        if shortcut.mods.cmd {
            let binding = register_win_key(key, shortcut, self.win_tx.clone(), self.wake.clone())?;
            self.windows.insert(shortcut, binding);
        } else {
            self.global.register(shortcut, &format!("Possu {key}"))?;
        }
        Ok(shortcut)
    }
    pub fn unregister(&mut self, key: Shortcut) {
        if key.mods.cmd {
            self.windows.remove(&key);
        } else {
            self.global.unregister(key);
        }
    }
}

// CPUI handles ordinary chords. The platform adapter also supports Win.
use possu_platform::hotkey::WinKey;
fn register_win_key(
    chord: &str,
    shortcut: Shortcut,
    out: mpsc::Sender<Shortcut>,
    wake: Waker,
) -> Result<WinKey, Error> {
    WinKey::register(chord, move || {
        if out.send(shortcut).is_ok() {
            wake.wake();
        }
    })
    .map_err(|e| {
        if e.kind() == std::io::ErrorKind::InvalidInput {
            Error::Unsupported
        } else {
            Error::Unavailable(e.to_string())
        }
    })?
    .ok_or(Error::Taken)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "briefly registers single keys on the Windows desktop"]
    fn single_key_registration() {
        let mut keys = Keys::new(Waker::new(|| {})).unwrap();
        for label in ["K", "7", "`"] {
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
