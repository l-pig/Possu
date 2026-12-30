//! Settings, tray and shortcut integration for the portable pin window.
#![forbid(unsafe_code)]
use super::{Desktop, Point, Surface, area};
use crate::{
    pin_shortcut::{Binding, Shortcut},
    pins,
};
use possu_capture::{
    overlay::{KeyCode, ModifiersState},
    pin::{self, Action, Controls},
};
use std::{
    fs::File,
    time::{Duration, Instant},
};

struct Controller {
    owner: Option<(Binding, File)>,
    channel: Option<pins::Session>,
    key: Shortcut,
    through: bool,
    retry: Instant,
}
impl Controller {
    fn new(w: i32, h: i32) -> Self {
        Self {
            channel: pins::Session::new(format!("{w}×{h}")),
            key: Shortcut::load(),
            through: false,
            owner: None,
            retry: Instant::now(),
        }
    }
    fn claim(&mut self) -> bool {
        let Some(channel) = &self.channel else {
            return false;
        };
        self.retry = Instant::now() + Duration::from_millis(300);
        match channel.claim() {
            Ok(Some(lock)) => {
                let Some(binding) = Binding::register(&self.key) else {
                    return false;
                };
                self.owner = Some((binding, lock));
                true
            }
            Ok(None) => true,
            Err(()) => false,
        }
    }
}
impl Controls for Controller {
    fn focus(&mut self, on: bool) {
        if let Some(c) = &self.channel {
            c.set("focused", on);
        }
    }
    fn matches(&self, key: KeyCode, m: ModifiersState) -> bool {
        self.key.matches(key, m)
    }
    fn menu(&self) -> Option<Action> {
        use muri::{Menu, Row};
        match pins::menu(
            Menu::new()
                .row(Row::new("through").label(format!("鼠标穿透    {}", self.key.label)))
                .row(Row::new("close").label("关闭贴图    Esc")),
        )
        .as_deref()
        {
            Some("through") => Some(Action::Enable),
            Some("close") => Some(Action::Close),
            _ => None,
        }
    }
    fn warning(&self, reason: &str) {
        if let Err(err) = crate::popup::ask(crate::popup::Request::Warning(reason.into())) {
            eprintln!("Possu: {reason} ({err})");
        }
    }
    fn through(&mut self, on: bool) -> bool {
        if on && !self.claim() {
            return false;
        }
        if !on {
            self.owner = None;
        }
        self.through = on
            && self
                .channel
                .as_ref()
                .is_some_and(|c| c.set("through", true));
        if !self.through {
            self.owner = None;
            if let Some(c) = &self.channel {
                c.set("through", false);
            }
        }
        self.through == on
    }
    fn poll(&mut self) -> Option<Action> {
        let c = self.channel.as_ref()?;
        let changed = c.pending();
        if changed && c.take("close") && self.through {
            return Some(Action::Close);
        }
        if changed && c.take("reload") {
            let key = Shortcut::load();
            if self.key != key {
                self.key = key;
                self.owner = None;
                self.retry = Instant::now();
            }
        }
        let pressed = self
            .owner
            .as_ref()
            .is_some_and(|(binding, _)| binding.pressed());
        if pressed {
            c.dispatch();
        }
        if (changed || pressed) && c.take("restore") && self.through {
            return Some(Action::Restore);
        }
        if changed && c.take("enable") && !self.through {
            return Some(Action::Enable);
        }
        if self.through && self.owner.is_none() && Instant::now() >= self.retry && !self.claim() {
            return Some(Action::Restore);
        }
        None
    }
}
pub(super) fn pin(image: Surface, origin: Point) {
    let desktop = Desktop::open();
    let mut controller = Controller::new(image.w, image.h);
    if let Err(err) = pin::run(
        image.rgb(),
        area(origin.x, origin.y, image.w, image.h),
        desktop.as_ref().map_or(&[], Desktop::displays),
        &mut controller,
        super::session::configure_loop,
    ) {
        controller.warning(&err);
    }
}

#[cfg(test)]
#[test]
#[ignore = "registers one temporary global shortcut in an isolated desktop"]
fn pin_passthrough() {
    let root = tempfile::tempdir().unwrap();
    let controller = || Controller {
        channel: Some(pins::Session::open(root.path(), "300×180".into()).unwrap()),
        key: Shortcut::from_preferences("key=8|Ctrl+Alt+F11"),
        through: false,
        owner: None,
        retry: Instant::now(),
    };
    let mut first = controller();
    let mut other = controller();
    let reserved = Binding::register(&first.key).unwrap();
    assert!(!first.through(true));
    assert!(!first.through);
    drop(reserved);
    assert!(first.through(true));
    assert!(other.through(true));
    assert!(first.owner.is_some() && other.owner.is_none());
    assert!(first.through(false));
    other.retry = Instant::now();
    assert!(other.poll().is_none() && other.owner.is_some());
    other.channel.as_ref().unwrap().dispatch();
    let until = Instant::now() + Duration::from_secs(1);
    while !matches!(other.poll(), Some(Action::Restore)) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(other.through(false));
    assert!(Binding::register(&other.key).is_some());
}
