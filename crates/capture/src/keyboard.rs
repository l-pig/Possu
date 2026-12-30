//! Physical shortcuts for the editor. Text and IME commits use the text input path.
use crate::{model::Tool, overlay::KeyCode};

pub fn tool(key: KeyCode) -> Option<Tool> {
    use KeyCode::*;
    Some(match key {
        KeyR => Tool::Rect,
        KeyO => Tool::Oval,
        KeyA => Tool::Arrow,
        KeyP | KeyB => Tool::Pen,
        KeyH => Tool::Highlighter,
        KeyE => Tool::Eraser,
        KeyM => Tool::Mosaic,
        KeyT => Tool::Text,
        KeyN => Tool::Number,
        _ => return None,
    })
}

pub fn property_char(key: KeyCode, size: bool) -> Option<char> {
    use KeyCode::*;
    Some(match key {
        Digit0 | Numpad0 => '0',
        Digit1 | Numpad1 => '1',
        Digit2 | Numpad2 => '2',
        Digit3 | Numpad3 => '3',
        Digit4 | Numpad4 => '4',
        Digit5 | Numpad5 => '5',
        Digit6 | Numpad6 => '6',
        Digit7 | Numpad7 => '7',
        Digit8 | Numpad8 => '8',
        Digit9 | Numpad9 => '9',
        KeyA if !size => 'A',
        KeyB if !size => 'B',
        KeyC if !size => 'C',
        KeyD if !size => 'D',
        KeyE if !size => 'E',
        KeyF if !size => 'F',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;
    #[test]
    fn shortcuts_follow_toolbar_order_and_keep_pen_alias() {
        let keys = [KeyR, KeyO, KeyA, KeyP, KeyH, KeyE, KeyM, KeyT, KeyN];
        assert_eq!(keys.map(tool), crate::model::TOOLS.map(Some));
        assert_eq!(tool(KeyB), Some(Tool::Pen));
        assert_eq!(tool(F3), None);
    }

    #[test]
    fn numeric_keypad_and_hex_input() {
        let digits = [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        let pad = [
            Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8,
            Numpad9,
        ];
        for (n, (digit, key)) in digits.into_iter().zip(pad).enumerate() {
            for size in [false, true] {
                assert_eq!(property_char(digit, size), char::from_digit(n as u32, 10));
                assert_eq!(property_char(key, size), property_char(digit, size));
            }
        }
        for (key, c) in [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF]
            .into_iter()
            .zip("ABCDEF".chars())
        {
            assert_eq!(property_char(key, false), Some(c));
            assert_eq!(property_char(key, true), None);
        }
        assert_eq!(property_char(KeyG, false), None);
    }
}
