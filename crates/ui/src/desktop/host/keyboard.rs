//! Supplement CPUI shortcuts only while the launcher owns keyboard focus.
//! CPUI doesn't expose key-up, Super on Windows, or Ctrl+Alt with no logical key.
use super::*;
use device_query::{DeviceState, Keycode as K};
use std::time::Duration;

pub(super) fn animations_enabled() -> bool {
    mundy::Preferences::once_blocking(mundy::Interest::ReducedMotion, Duration::from_millis(100))
        .is_none_or(|prefs| !prefs.reduced_motion.is_reduce())
}

#[derive(Default)]
pub(super) struct Keyboard {
    held: Option<K>,
}
#[derive(Default)]
pub(super) struct Sample {
    pub enter: bool,
    logo: bool,
    ctrl_alt: bool,
    pub hint: bool,
    pub fallback: Option<KeyEvent>,
}

impl Sample {
    pub fn augment(&self, mut event: KeyEvent) -> KeyEvent {
        event.logo = self.logo;
        if self.ctrl_alt {
            event.mods.ctrl = true;
            event.mods.alt = true;
        }
        event
    }
}

impl Keyboard {
    pub fn sample(
        &mut self,
        s: &mut Launcher,
        ui: &mut cpui::Ui<'_>,
        focused: bool,
        tx: &mut Tx,
    ) -> Sample {
        let recording = s.settings == Some(2) && s.recording.is_some();
        #[cfg(feature = "visual-test")]
        if crate::visual() {
            return match tx.simulate_chord.take() {
                Some(letter) => self.read(
                    recording,
                    if letter {
                        &[K::LControl, K::LAlt, K::A]
                    } else {
                        &[K::LControl, K::LAlt]
                    },
                    false,
                ),
                None => Sample::default(),
            };
        }
        if !focused || tx.hidden || (!recording && !tx.repeat && ui.input().shortcuts.is_empty()) {
            self.held = None;
            return Sample::default();
        }
        let down = DeviceState::new().query_keymap();
        let sample = self.read(recording, &down, !ui.input().shortcuts.is_empty());
        if recording || sample.enter {
            ui.request_repaint_after(Duration::from_millis(12));
        }
        sample
    }

    fn read(&mut self, recording: bool, down: &[K], has_shortcut: bool) -> Sample {
        let has = |a, b| down.contains(&a) || down.contains(&b);
        let mut sample = Sample {
            enter: has(K::Enter, K::NumpadEnter),
            logo: has(K::LMeta, K::RMeta),
            ctrl_alt: recording && has(K::LControl, K::RControl) && has(K::LAlt, K::RAlt),
            ..Default::default()
        };
        if !recording {
            self.held = None;
            return sample;
        }
        let pressed = down
            .iter()
            .find_map(|&k| key(k).map(|logical| (k, logical)));
        let previous = self.held;
        self.held = pressed.as_ref().map(|(k, _)| *k);
        if sample.ctrl_alt {
            if let Some((_, key)) = pressed {
                if !has_shortcut && previous != self.held {
                    sample.fallback = Some(KeyEvent {
                        key,
                        mods: cpui::Mods {
                            ctrl: true,
                            alt: true,
                            shift: has(K::LShift, K::RShift),
                            cmd: false,
                        },
                        logo: sample.logo,
                    });
                }
            } else {
                sample.hint = true;
            }
        }
        sample
    }
}

fn key(k: K) -> Option<Key> {
    match k {
        K::LControl
        | K::RControl
        | K::LAlt
        | K::RAlt
        | K::LShift
        | K::RShift
        | K::LMeta
        | K::RMeta => None,
        K::Tab => Some(Key::Tab),
        K::Enter | K::NumpadEnter => Some(Key::Enter),
        K::Space => Some(Key::Text(" ".into())),
        K::Grave => Some(Key::Text("`".into())),
        _ => {
            let name = k.to_string();
            if let Some(n) = name.strip_prefix('F').and_then(|v| v.parse::<u8>().ok()) {
                return (1..=12).contains(&n).then_some(Key::Function(n));
            }
            let text = name.strip_prefix("Key").unwrap_or(&name);
            (text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric())
                .then(|| Key::Text(text.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_only_for_fresh_chords_missing_from_cpui() {
        let mut reader = Keyboard::default();
        let chord = [K::LControl, K::RAlt, K::RShift, K::LMeta, K::A];
        assert!(!reader.read(false, &chord, false).hint);
        assert!(reader.read(true, &chord[..4], false).hint);
        let event = reader.read(true, &chord, false).fallback.unwrap();
        assert_eq!(
            system::chord(&event).as_deref(),
            Some("Ctrl+Alt+Shift+Win+A")
        );
        assert!(reader.read(true, &chord, false).fallback.is_none());
        assert!(!reader.read(true, &[], false).enter);
        assert!(reader.read(true, &chord, true).fallback.is_none());
        assert!(reader.read(true, &chord, false).fallback.is_none());
        assert!(reader.read(false, &[K::Enter], false).enter);
    }
    #[test]
    fn ctrl_alt_non_text_keys() {
        for (physical, logical) in [
            (K::A, Key::Text("A".into())),
            (K::Key3, Key::Text("3".into())),
            (K::F, Key::Text("F".into())),
            (K::F12, Key::Function(12)),
            (K::Grave, Key::Text("`".into())),
            (K::Space, Key::Text(" ".into())),
            (K::Tab, Key::Tab),
            (K::Enter, Key::Enter),
        ] {
            assert!(key(physical) == Some(logical));
        }
        assert!(key(K::LAlt).is_none());
        assert!(key(K::F13).is_none());
    }
}
