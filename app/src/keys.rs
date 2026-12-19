use gpui::{Keystroke, Modifiers};
use nerdr_core_protocol::input::{Key, KeyAction, KeyEvent, Mod};

#[derive(Debug)]
pub enum Action {
    Send(KeyEvent),
    /// Left to the platform's text input, so dead keys and IME can compose.
    Text,
    Ignore,
}

pub fn mods(m: &Modifiers, shift: bool) -> Vec<Mod> {
    let mut mods = Vec::new();
    if shift {
        mods.push(Mod::Shift);
    }
    if m.control {
        mods.push(Mod::Ctrl);
    }
    if m.alt {
        mods.push(Mod::Alt);
    }
    mods
}

/// Command is handled by the app before this.
pub fn translate(k: &Keystroke, held: bool) -> Action {
    let m = &k.modifiers;
    let send = |key: Key, shift: bool| {
        Action::Send(KeyEvent {
            key,
            mods: mods(m, shift),
            action: if held { KeyAction::Repeat } else { KeyAction::Press },
            text: None,
            unshifted: None,
        })
    };
    if let Some(key) = named(&k.key) {
        if key == Key::Space && !m.control && !m.alt {
            return Action::Text;
        }
        return send(key, m.shift);
    }
    if m.control {
        return match character(&k.key) {
            Some((key, shifted)) => send(key, m.shift || shifted),
            None => Action::Ignore,
        };
    }
    // Option types characters on most layouts other than US ({[]}| on Norwegian), so a
    // key that gives one is text and not Alt.
    if m.alt {
        let types_other = k.key_char.as_deref().is_some_and(|c| !c.eq_ignore_ascii_case(&k.key));
        if !types_other && let Some((key, shifted)) = character(&k.key) {
            return send(key, m.shift || shifted);
        }
    }
    Action::Text
}

fn named(key: &str) -> Option<Key> {
    Some(match key {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "space" => Key::Space,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        f if f.starts_with('f') && f.len() > 1 => {
            let n: usize = f[1..].parse().ok()?;
            const F: [Key; 25] = [
                Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9,
                Key::F10, Key::F11, Key::F12, Key::F13, Key::F14, Key::F15, Key::F16, Key::F17,
                Key::F18, Key::F19, Key::F20, Key::F21, Key::F22, Key::F23, Key::F24, Key::F25,
            ];
            *F.get(n.checked_sub(1)?)?
        }
        _ => return None,
    })
}

/// The key on a US layout, and whether the character needs Shift there. GPUI gives the
/// shifted character for punctuation and clears Shift.
fn character(key: &str) -> Option<(Key, bool)> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    const LETTERS: [Key; 26] = [
        Key::KeyA, Key::KeyB, Key::KeyC, Key::KeyD, Key::KeyE, Key::KeyF, Key::KeyG, Key::KeyH,
        Key::KeyI, Key::KeyJ, Key::KeyK, Key::KeyL, Key::KeyM, Key::KeyN, Key::KeyO, Key::KeyP,
        Key::KeyQ, Key::KeyR, Key::KeyS, Key::KeyT, Key::KeyU, Key::KeyV, Key::KeyW, Key::KeyX,
        Key::KeyY, Key::KeyZ,
    ];
    const DIGITS: [Key; 10] = [
        Key::Digit0, Key::Digit1, Key::Digit2, Key::Digit3, Key::Digit4, Key::Digit5,
        Key::Digit6, Key::Digit7, Key::Digit8, Key::Digit9,
    ];
    Some(match c {
        'a'..='z' => (LETTERS[(c as u8 - b'a') as usize], false),
        'A'..='Z' => (LETTERS[(c as u8 - b'A') as usize], true),
        '0'..='9' => (DIGITS[(c as u8 - b'0') as usize], false),
        '-' => (Key::Minus, false),
        '_' => (Key::Minus, true),
        '=' => (Key::Equal, false),
        '+' => (Key::Equal, true),
        '[' => (Key::BracketLeft, false),
        '{' => (Key::BracketLeft, true),
        ']' => (Key::BracketRight, false),
        '}' => (Key::BracketRight, true),
        '\\' => (Key::Backslash, false),
        '|' => (Key::Backslash, true),
        ';' => (Key::Semicolon, false),
        ':' => (Key::Semicolon, true),
        '\'' => (Key::Quote, false),
        '"' => (Key::Quote, true),
        ',' => (Key::Comma, false),
        '<' => (Key::Comma, true),
        '.' => (Key::Period, false),
        '>' => (Key::Period, true),
        '/' => (Key::Slash, false),
        '?' => (Key::Slash, true),
        '`' => (Key::Backquote, false),
        '~' => (Key::Backquote, true),
        '@' => (Key::Digit2, true),
        '^' => (Key::Digit6, true),
        _ => return None,
    })
}

/// Ctrl+Z stops Claude Code, and in nerdr no shell is there to bring it back with `fg`.
pub fn for_claude(key: KeyEvent) -> Option<KeyEvent> {
    (key.key != Key::KeyZ || key.mods != [Mod::Ctrl]).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn stroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: key_char.map(Into::into),
        }
    }

    fn sent(a: Action) -> (Key, Vec<Mod>) {
        match a {
            Action::Send(e) => (e.key, e.mods),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plain_characters_go_to_text_input() {
        assert!(matches!(translate(&stroke("a", Some("a"), Modifiers::default()), false), Action::Text));
        assert!(matches!(translate(&stroke("space", Some(" "), Modifiers::default()), false), Action::Text));
    }

    #[test]
    fn ctrl_z_in_a_claude_is_dropped_and_other_keys_are_left() {
        let ctrl = Modifiers { control: true, ..Modifiers::default() };
        let key = |k: &str, m: Modifiers| match translate(&stroke(k, None, m), false) {
            Action::Send(e) => for_claude(e).map(|e| e.key),
            other => panic!("{other:?}"),
        };
        assert_eq!(key("z", ctrl), None);
        assert_eq!(key("z", Modifiers { shift: true, ..ctrl }), Some(Key::KeyZ));
        assert_eq!(key("c", ctrl), Some(Key::KeyC));
    }

    #[test]
    fn control_keys_are_sent_as_keys() {
        let ctrl = Modifiers { control: true, ..Modifiers::default() };
        assert_eq!(sent(translate(&stroke("c", None, ctrl), false)), (Key::KeyC, vec![Mod::Ctrl]));
        assert_eq!(
            sent(translate(&stroke("_", None, ctrl), false)),
            (Key::Minus, vec![Mod::Shift, Mod::Ctrl])
        );
    }

    #[test]
    fn shift_enter_keeps_shift() {
        let shift = Modifiers { shift: true, ..Modifiers::default() };
        assert_eq!(
            sent(translate(&stroke("enter", Some("\n"), shift), false)),
            (Key::Enter, vec![Mod::Shift])
        );
    }

    #[test]
    fn option_that_types_a_character_is_text() {
        let alt = Modifiers { alt: true, ..Modifiers::default() };
        assert!(matches!(translate(&stroke("8", Some("["), alt), false), Action::Text));
        assert_eq!(sent(translate(&stroke("left", None, alt), false)), (Key::ArrowLeft, vec![Mod::Alt]));
    }

    #[test]
    fn function_keys_by_number() {
        assert_eq!(sent(translate(&stroke("f12", None, Modifiers::default()), false)).0, Key::F12);
        assert!(matches!(translate(&stroke("f", Some("f"), Modifiers::default()), false), Action::Text));
    }
}
