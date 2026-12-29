//! The launcher and standby already pump messages on the registering thread.
//! Share a single lazy global-hotkey manager until its final Win chord is dropped.
#![forbid(unsafe_code)]
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{HotKey, Modifiers},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Once,
};

type Callback = Rc<dyn Fn()>;
thread_local! {
    static MANAGER:RefCell<Weak<GlobalHotKeyManager>>=RefCell::default();
    static BINDINGS:RefCell<HashMap<u32,Callback>>=RefCell::default();
}
pub struct WinKey {
    manager: Rc<GlobalHotKeyManager>,
    key: HotKey,
}
fn parse(chord: &str) -> Option<HotKey> {
    let normalized = chord
        .split('+')
        .map(|s| {
            if s.eq_ignore_ascii_case("win") {
                "Super"
            } else {
                s
            }
        })
        .collect::<Vec<_>>()
        .join("+");
    let key: HotKey = normalized.parse().ok()?;
    key.mods.contains(Modifiers::META).then_some(key)
}
fn dispatch(event: GlobalHotKeyEvent) {
    if event.state == HotKeyState::Pressed
        && let Some(callback) = BINDINGS.with_borrow(|bindings| bindings.get(&event.id).cloned())
    {
        callback();
    }
}
impl WinKey {
    pub fn register(chord: &str, fire: impl Fn() + 'static) -> std::io::Result<Option<Self>> {
        let key = parse(chord).ok_or(std::io::ErrorKind::InvalidInput)?;
        if BINDINGS.with_borrow(|bindings| bindings.contains_key(&key.id())) {
            return Ok(None);
        }
        static INIT: Once = Once::new();
        INIT.call_once(|| GlobalHotKeyEvent::set_event_handler(Some(dispatch)));
        let manager = if let Some(m) = MANAGER.with_borrow(Weak::upgrade) {
            m
        } else {
            let m = Rc::new(GlobalHotKeyManager::new().map_err(std::io::Error::other)?);
            MANAGER.set(Rc::downgrade(&m));
            m
        };
        match manager.register(key) {
            Ok(()) => {}
            Err(global_hotkey::Error::AlreadyRegistered(_)) => return Ok(None),
            Err(e) => return Err(std::io::Error::other(e)),
        }
        BINDINGS.with_borrow_mut(|bindings| bindings.insert(key.id(), Rc::new(fire)));
        Ok(Some(Self { manager, key }))
    }
}
impl Drop for WinKey {
    fn drop(&mut self) {
        BINDINGS.with_borrow_mut(|bindings| bindings.remove(&self.key.id()));
        let _ = self.manager.unregister(self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn win_chords() {
        for chord in [
            "Win+Shift+K",
            "Ctrl+Alt+Win+F12",
            "win+Space",
            "Win+4",
            "Win+Tab",
            "Win+Enter",
        ] {
            assert!(parse(chord).is_some(), "{chord}");
        }
        assert!(parse("Ctrl+Alt+A").is_none());
    }
    #[test]
    fn binding_lifetime() {
        let hits = Rc::new(std::cell::Cell::new(0));
        let count = hits.clone();
        let name = "Ctrl+Alt+Shift+Win+F11";
        let binding = WinKey::register(name, move || count.set(count.get() + 1))
            .unwrap()
            .unwrap();
        assert!(WinKey::register(name, || {}).unwrap().is_none());
        let id = binding.key.id();
        dispatch(GlobalHotKeyEvent {
            id,
            state: HotKeyState::Pressed,
        });
        dispatch(GlobalHotKeyEvent {
            id,
            state: HotKeyState::Released,
        });
        drop(binding);
        dispatch(GlobalHotKeyEvent {
            id,
            state: HotKeyState::Pressed,
        });
        assert_eq!(hits.get(), 1);
        assert!(WinKey::register(name, || {}).unwrap().is_some());
    }
}
