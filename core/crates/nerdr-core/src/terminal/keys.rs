use ghostty_sys::*;
use nerdr_core_protocol::input::{Key, KeyAction, Mod, MouseAction, MouseButton};

pub fn mods(mods: &[Mod]) -> GhosttyMods {
    mods.iter().fold(0, |acc, m| {
        acc | match m {
            Mod::Shift => GHOSTTY_MODS_SHIFT,
            Mod::Ctrl => GHOSTTY_MODS_CTRL,
            Mod::Alt => GHOSTTY_MODS_ALT,
            Mod::Super => GHOSTTY_MODS_SUPER,
            Mod::CapsLock => GHOSTTY_MODS_CAPS_LOCK,
            Mod::NumLock => GHOSTTY_MODS_NUM_LOCK,
        } as GhosttyMods
    })
}

pub fn key_action(action: KeyAction) -> GhosttyKeyAction {
    match action {
        KeyAction::Press => GHOSTTY_KEY_ACTION_PRESS,
        KeyAction::Repeat => GHOSTTY_KEY_ACTION_REPEAT,
        KeyAction::Release => GHOSTTY_KEY_ACTION_RELEASE,
    }
}

pub fn mouse_action(action: MouseAction) -> GhosttyMouseAction {
    match action {
        MouseAction::Press => GHOSTTY_MOUSE_ACTION_PRESS,
        MouseAction::Release => GHOSTTY_MOUSE_ACTION_RELEASE,
        MouseAction::Motion => GHOSTTY_MOUSE_ACTION_MOTION,
    }
}

/// Numbered as xterm does: 4 to 7 are the wheel.
pub fn mouse_button(button: MouseButton) -> GhosttyMouseButton {
    match button {
        MouseButton::Left => GHOSTTY_MOUSE_BUTTON_LEFT,
        MouseButton::Right => GHOSTTY_MOUSE_BUTTON_RIGHT,
        MouseButton::Middle => GHOSTTY_MOUSE_BUTTON_MIDDLE,
        MouseButton::WheelUp => GHOSTTY_MOUSE_BUTTON_FOUR,
        MouseButton::WheelDown => GHOSTTY_MOUSE_BUTTON_FIVE,
        MouseButton::WheelLeft => GHOSTTY_MOUSE_BUTTON_SIX,
        MouseButton::WheelRight => GHOSTTY_MOUSE_BUTTON_SEVEN,
        MouseButton::Back => GHOSTTY_MOUSE_BUTTON_EIGHT,
        MouseButton::Forward => GHOSTTY_MOUSE_BUTTON_NINE,
    }
}

pub fn is_wheel(button: MouseButton) -> bool {
    matches!(
        button,
        MouseButton::WheelUp
            | MouseButton::WheelDown
            | MouseButton::WheelLeft
            | MouseButton::WheelRight
    )
}

pub fn ghostty_key(key: Key) -> GhosttyKey {
    match key {
        Key::Backquote => GHOSTTY_KEY_BACKQUOTE,
        Key::Backslash => GHOSTTY_KEY_BACKSLASH,
        Key::BracketLeft => GHOSTTY_KEY_BRACKET_LEFT,
        Key::BracketRight => GHOSTTY_KEY_BRACKET_RIGHT,
        Key::Comma => GHOSTTY_KEY_COMMA,
        Key::Digit0 => GHOSTTY_KEY_DIGIT_0,
        Key::Digit1 => GHOSTTY_KEY_DIGIT_1,
        Key::Digit2 => GHOSTTY_KEY_DIGIT_2,
        Key::Digit3 => GHOSTTY_KEY_DIGIT_3,
        Key::Digit4 => GHOSTTY_KEY_DIGIT_4,
        Key::Digit5 => GHOSTTY_KEY_DIGIT_5,
        Key::Digit6 => GHOSTTY_KEY_DIGIT_6,
        Key::Digit7 => GHOSTTY_KEY_DIGIT_7,
        Key::Digit8 => GHOSTTY_KEY_DIGIT_8,
        Key::Digit9 => GHOSTTY_KEY_DIGIT_9,
        Key::Equal => GHOSTTY_KEY_EQUAL,
        Key::IntlBackslash => GHOSTTY_KEY_INTL_BACKSLASH,
        Key::IntlRo => GHOSTTY_KEY_INTL_RO,
        Key::IntlYen => GHOSTTY_KEY_INTL_YEN,
        Key::KeyA => GHOSTTY_KEY_A,
        Key::KeyB => GHOSTTY_KEY_B,
        Key::KeyC => GHOSTTY_KEY_C,
        Key::KeyD => GHOSTTY_KEY_D,
        Key::KeyE => GHOSTTY_KEY_E,
        Key::KeyF => GHOSTTY_KEY_F,
        Key::KeyG => GHOSTTY_KEY_G,
        Key::KeyH => GHOSTTY_KEY_H,
        Key::KeyI => GHOSTTY_KEY_I,
        Key::KeyJ => GHOSTTY_KEY_J,
        Key::KeyK => GHOSTTY_KEY_K,
        Key::KeyL => GHOSTTY_KEY_L,
        Key::KeyM => GHOSTTY_KEY_M,
        Key::KeyN => GHOSTTY_KEY_N,
        Key::KeyO => GHOSTTY_KEY_O,
        Key::KeyP => GHOSTTY_KEY_P,
        Key::KeyQ => GHOSTTY_KEY_Q,
        Key::KeyR => GHOSTTY_KEY_R,
        Key::KeyS => GHOSTTY_KEY_S,
        Key::KeyT => GHOSTTY_KEY_T,
        Key::KeyU => GHOSTTY_KEY_U,
        Key::KeyV => GHOSTTY_KEY_V,
        Key::KeyW => GHOSTTY_KEY_W,
        Key::KeyX => GHOSTTY_KEY_X,
        Key::KeyY => GHOSTTY_KEY_Y,
        Key::KeyZ => GHOSTTY_KEY_Z,
        Key::Minus => GHOSTTY_KEY_MINUS,
        Key::Period => GHOSTTY_KEY_PERIOD,
        Key::Quote => GHOSTTY_KEY_QUOTE,
        Key::Semicolon => GHOSTTY_KEY_SEMICOLON,
        Key::Slash => GHOSTTY_KEY_SLASH,
        Key::AltLeft => GHOSTTY_KEY_ALT_LEFT,
        Key::AltRight => GHOSTTY_KEY_ALT_RIGHT,
        Key::Backspace => GHOSTTY_KEY_BACKSPACE,
        Key::CapsLock => GHOSTTY_KEY_CAPS_LOCK,
        Key::ContextMenu => GHOSTTY_KEY_CONTEXT_MENU,
        Key::ControlLeft => GHOSTTY_KEY_CONTROL_LEFT,
        Key::ControlRight => GHOSTTY_KEY_CONTROL_RIGHT,
        Key::Enter => GHOSTTY_KEY_ENTER,
        Key::MetaLeft => GHOSTTY_KEY_META_LEFT,
        Key::MetaRight => GHOSTTY_KEY_META_RIGHT,
        Key::ShiftLeft => GHOSTTY_KEY_SHIFT_LEFT,
        Key::ShiftRight => GHOSTTY_KEY_SHIFT_RIGHT,
        Key::Space => GHOSTTY_KEY_SPACE,
        Key::Tab => GHOSTTY_KEY_TAB,
        Key::Convert => GHOSTTY_KEY_CONVERT,
        Key::KanaMode => GHOSTTY_KEY_KANA_MODE,
        Key::NonConvert => GHOSTTY_KEY_NON_CONVERT,
        Key::Delete => GHOSTTY_KEY_DELETE,
        Key::End => GHOSTTY_KEY_END,
        Key::Help => GHOSTTY_KEY_HELP,
        Key::Home => GHOSTTY_KEY_HOME,
        Key::Insert => GHOSTTY_KEY_INSERT,
        Key::PageDown => GHOSTTY_KEY_PAGE_DOWN,
        Key::PageUp => GHOSTTY_KEY_PAGE_UP,
        Key::ArrowDown => GHOSTTY_KEY_ARROW_DOWN,
        Key::ArrowLeft => GHOSTTY_KEY_ARROW_LEFT,
        Key::ArrowRight => GHOSTTY_KEY_ARROW_RIGHT,
        Key::ArrowUp => GHOSTTY_KEY_ARROW_UP,
        Key::NumLock => GHOSTTY_KEY_NUM_LOCK,
        Key::Numpad0 => GHOSTTY_KEY_NUMPAD_0,
        Key::Numpad1 => GHOSTTY_KEY_NUMPAD_1,
        Key::Numpad2 => GHOSTTY_KEY_NUMPAD_2,
        Key::Numpad3 => GHOSTTY_KEY_NUMPAD_3,
        Key::Numpad4 => GHOSTTY_KEY_NUMPAD_4,
        Key::Numpad5 => GHOSTTY_KEY_NUMPAD_5,
        Key::Numpad6 => GHOSTTY_KEY_NUMPAD_6,
        Key::Numpad7 => GHOSTTY_KEY_NUMPAD_7,
        Key::Numpad8 => GHOSTTY_KEY_NUMPAD_8,
        Key::Numpad9 => GHOSTTY_KEY_NUMPAD_9,
        Key::NumpadAdd => GHOSTTY_KEY_NUMPAD_ADD,
        Key::NumpadBackspace => GHOSTTY_KEY_NUMPAD_BACKSPACE,
        Key::NumpadClear => GHOSTTY_KEY_NUMPAD_CLEAR,
        Key::NumpadClearEntry => GHOSTTY_KEY_NUMPAD_CLEAR_ENTRY,
        Key::NumpadComma => GHOSTTY_KEY_NUMPAD_COMMA,
        Key::NumpadDecimal => GHOSTTY_KEY_NUMPAD_DECIMAL,
        Key::NumpadDivide => GHOSTTY_KEY_NUMPAD_DIVIDE,
        Key::NumpadEnter => GHOSTTY_KEY_NUMPAD_ENTER,
        Key::NumpadEqual => GHOSTTY_KEY_NUMPAD_EQUAL,
        Key::NumpadMemoryAdd => GHOSTTY_KEY_NUMPAD_MEMORY_ADD,
        Key::NumpadMemoryClear => GHOSTTY_KEY_NUMPAD_MEMORY_CLEAR,
        Key::NumpadMemoryRecall => GHOSTTY_KEY_NUMPAD_MEMORY_RECALL,
        Key::NumpadMemoryStore => GHOSTTY_KEY_NUMPAD_MEMORY_STORE,
        Key::NumpadMemorySubtract => GHOSTTY_KEY_NUMPAD_MEMORY_SUBTRACT,
        Key::NumpadMultiply => GHOSTTY_KEY_NUMPAD_MULTIPLY,
        Key::NumpadParenLeft => GHOSTTY_KEY_NUMPAD_PAREN_LEFT,
        Key::NumpadParenRight => GHOSTTY_KEY_NUMPAD_PAREN_RIGHT,
        Key::NumpadSubtract => GHOSTTY_KEY_NUMPAD_SUBTRACT,
        Key::NumpadSeparator => GHOSTTY_KEY_NUMPAD_SEPARATOR,
        Key::NumpadUp => GHOSTTY_KEY_NUMPAD_UP,
        Key::NumpadDown => GHOSTTY_KEY_NUMPAD_DOWN,
        Key::NumpadRight => GHOSTTY_KEY_NUMPAD_RIGHT,
        Key::NumpadLeft => GHOSTTY_KEY_NUMPAD_LEFT,
        Key::NumpadBegin => GHOSTTY_KEY_NUMPAD_BEGIN,
        Key::NumpadHome => GHOSTTY_KEY_NUMPAD_HOME,
        Key::NumpadEnd => GHOSTTY_KEY_NUMPAD_END,
        Key::NumpadInsert => GHOSTTY_KEY_NUMPAD_INSERT,
        Key::NumpadDelete => GHOSTTY_KEY_NUMPAD_DELETE,
        Key::NumpadPageUp => GHOSTTY_KEY_NUMPAD_PAGE_UP,
        Key::NumpadPageDown => GHOSTTY_KEY_NUMPAD_PAGE_DOWN,
        Key::Escape => GHOSTTY_KEY_ESCAPE,
        Key::F1 => GHOSTTY_KEY_F1,
        Key::F2 => GHOSTTY_KEY_F2,
        Key::F3 => GHOSTTY_KEY_F3,
        Key::F4 => GHOSTTY_KEY_F4,
        Key::F5 => GHOSTTY_KEY_F5,
        Key::F6 => GHOSTTY_KEY_F6,
        Key::F7 => GHOSTTY_KEY_F7,
        Key::F8 => GHOSTTY_KEY_F8,
        Key::F9 => GHOSTTY_KEY_F9,
        Key::F10 => GHOSTTY_KEY_F10,
        Key::F11 => GHOSTTY_KEY_F11,
        Key::F12 => GHOSTTY_KEY_F12,
        Key::F13 => GHOSTTY_KEY_F13,
        Key::F14 => GHOSTTY_KEY_F14,
        Key::F15 => GHOSTTY_KEY_F15,
        Key::F16 => GHOSTTY_KEY_F16,
        Key::F17 => GHOSTTY_KEY_F17,
        Key::F18 => GHOSTTY_KEY_F18,
        Key::F19 => GHOSTTY_KEY_F19,
        Key::F20 => GHOSTTY_KEY_F20,
        Key::F21 => GHOSTTY_KEY_F21,
        Key::F22 => GHOSTTY_KEY_F22,
        Key::F23 => GHOSTTY_KEY_F23,
        Key::F24 => GHOSTTY_KEY_F24,
        Key::F25 => GHOSTTY_KEY_F25,
        Key::Fn => GHOSTTY_KEY_FN,
        Key::FnLock => GHOSTTY_KEY_FN_LOCK,
        Key::PrintScreen => GHOSTTY_KEY_PRINT_SCREEN,
        Key::ScrollLock => GHOSTTY_KEY_SCROLL_LOCK,
        Key::Pause => GHOSTTY_KEY_PAUSE,
        Key::BrowserBack => GHOSTTY_KEY_BROWSER_BACK,
        Key::BrowserFavorites => GHOSTTY_KEY_BROWSER_FAVORITES,
        Key::BrowserForward => GHOSTTY_KEY_BROWSER_FORWARD,
        Key::BrowserHome => GHOSTTY_KEY_BROWSER_HOME,
        Key::BrowserRefresh => GHOSTTY_KEY_BROWSER_REFRESH,
        Key::BrowserSearch => GHOSTTY_KEY_BROWSER_SEARCH,
        Key::BrowserStop => GHOSTTY_KEY_BROWSER_STOP,
        Key::Eject => GHOSTTY_KEY_EJECT,
        Key::LaunchApp1 => GHOSTTY_KEY_LAUNCH_APP_1,
        Key::LaunchApp2 => GHOSTTY_KEY_LAUNCH_APP_2,
        Key::LaunchMail => GHOSTTY_KEY_LAUNCH_MAIL,
        Key::MediaPlayPause => GHOSTTY_KEY_MEDIA_PLAY_PAUSE,
        Key::MediaSelect => GHOSTTY_KEY_MEDIA_SELECT,
        Key::MediaStop => GHOSTTY_KEY_MEDIA_STOP,
        Key::MediaTrackNext => GHOSTTY_KEY_MEDIA_TRACK_NEXT,
        Key::MediaTrackPrevious => GHOSTTY_KEY_MEDIA_TRACK_PREVIOUS,
        Key::Power => GHOSTTY_KEY_POWER,
        Key::Sleep => GHOSTTY_KEY_SLEEP,
        Key::AudioVolumeDown => GHOSTTY_KEY_AUDIO_VOLUME_DOWN,
        Key::AudioVolumeMute => GHOSTTY_KEY_AUDIO_VOLUME_MUTE,
        Key::AudioVolumeUp => GHOSTTY_KEY_AUDIO_VOLUME_UP,
        Key::WakeUp => GHOSTTY_KEY_WAKE_UP,
        Key::Copy => GHOSTTY_KEY_COPY,
        Key::Cut => GHOSTTY_KEY_CUT,
        Key::Paste => GHOSTTY_KEY_PASTE,
    }
}

/// The character a key types without modifiers on a US layout.
pub fn us_unshifted(key: Key) -> Option<char> {
    let code = ghostty_key(key);
    Some(match key {
        Key::KeyA
        | Key::KeyB
        | Key::KeyC
        | Key::KeyD
        | Key::KeyE
        | Key::KeyF
        | Key::KeyG
        | Key::KeyH
        | Key::KeyI
        | Key::KeyJ
        | Key::KeyK
        | Key::KeyL
        | Key::KeyM
        | Key::KeyN
        | Key::KeyO
        | Key::KeyP
        | Key::KeyQ
        | Key::KeyR
        | Key::KeyS
        | Key::KeyT
        | Key::KeyU
        | Key::KeyV
        | Key::KeyW
        | Key::KeyX
        | Key::KeyY
        | Key::KeyZ => (b'a' + (code - GHOSTTY_KEY_A) as u8) as char,
        Key::Digit0
        | Key::Digit1
        | Key::Digit2
        | Key::Digit3
        | Key::Digit4
        | Key::Digit5
        | Key::Digit6
        | Key::Digit7
        | Key::Digit8
        | Key::Digit9 => (b'0' + (code - GHOSTTY_KEY_DIGIT_0) as u8) as char,
        Key::Backquote => '`',
        Key::Backslash => '\\',
        Key::BracketLeft => '[',
        Key::BracketRight => ']',
        Key::Comma => ',',
        Key::Equal => '=',
        Key::Minus => '-',
        Key::Period => '.',
        Key::Quote => '\'',
        Key::Semicolon => ';',
        Key::Slash => '/',
        Key::Space => ' ',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_maps_to_its_own_libghostty_key() {
        let mut seen = std::collections::HashSet::new();
        for key in Key::ALL {
            let code = ghostty_key(*key);
            assert_ne!(code, GHOSTTY_KEY_UNIDENTIFIED, "{key:?}");
            assert!(
                seen.insert(code),
                "{key:?} shares its code with another key"
            );
        }
        assert_eq!(seen.len(), Key::ALL.len());
    }

    #[test]
    fn a_few_keys_map_to_the_obvious_constant() {
        assert_eq!(ghostty_key(Key::Enter), GHOSTTY_KEY_ENTER);
        assert_eq!(ghostty_key(Key::KeyC), GHOSTTY_KEY_C);
        assert_eq!(ghostty_key(Key::ArrowUp), GHOSTTY_KEY_ARROW_UP);
        assert_eq!(ghostty_key(Key::Digit0), GHOSTTY_KEY_DIGIT_0);
    }

    #[test]
    fn us_unshifted_for_letters_digits_and_punctuation() {
        assert_eq!(us_unshifted(Key::KeyC), Some('c'));
        assert_eq!(us_unshifted(Key::KeyZ), Some('z'));
        assert_eq!(us_unshifted(Key::Digit7), Some('7'));
        assert_eq!(us_unshifted(Key::Slash), Some('/'));
        assert_eq!(us_unshifted(Key::Enter), None);
    }
}
