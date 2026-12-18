use serde::{Deserialize, Serialize};

/// Text that one terminal sends to another, as `send` and `nerdr ny` write it. The mark is
/// a contract: a hook looks for it to tell that the user did not type the message. A slash
/// command is marked too, so it becomes a prompt: its arguments could carry an approval.
pub fn from_terminal(sender: &str, text: &str) -> String {
    format!("[nerdr from {sender}] {text}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct InputParams {
    pub id: String,
    /// Encoded in order. If one is refused, none of them is written.
    pub events: Vec<InputEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputEvent {
    Key(KeyEvent),
    /// Typed or IME-committed text, written as UTF-8 and never bracketed. A message that a
    /// key submits afterwards is a `Paste` instead: a program may read both at once and take
    /// a long unbracketed read as a paste, Enter included.
    Text {
        text: String,
    },
    /// Bracketed when the program asked for it. Text that could run commands is
    /// refused with `unsafe_paste` unless `allow_unsafe` is set.
    Paste {
        text: String,
        #[serde(default)]
        allow_unsafe: bool,
    },
    Mouse(MouseEvent),
    /// Sent only to a program that asked for focus reports.
    Focus {
        focused: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct KeyEvent {
    pub key: Key,
    #[serde(default)]
    pub mods: Vec<Mod>,
    #[serde(default)]
    pub action: KeyAction,
    /// What the key types on the user's layout. Needed for Kitty's associated text and
    /// for layouts that are not US.
    #[serde(default)]
    pub text: Option<String>,
    /// The key's character without modifiers. Defaults to the US layout's.
    #[serde(default)]
    pub unshifted: Option<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum KeyAction {
    #[default]
    Press,
    Repeat,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Mod {
    Shift,
    Ctrl,
    Alt,
    Super,
    CapsLock,
    NumLock,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct MouseEvent {
    pub action: MouseAction,
    /// Absent for motion with no button held.
    #[serde(default)]
    pub button: Option<MouseButton>,
    /// 0-based cell on the visible screen.
    pub col: u16,
    pub row: u16,
    #[serde(default)]
    pub mods: Vec<Mod>,
}

/// A drag is `motion` with the button held; a wheel step is `press` of a `wheel_*` button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    Back,
    Forward,
}

/// Names are W3C `KeyboardEvent.code` values.
macro_rules! keys {
    ($($name:ident,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[cfg_attr(test, derive(schemars::JsonSchema))]
        pub enum Key {
            $($name,)*
        }

        impl Key {
            pub const ALL: &[Key] = &[$(Key::$name),*];
        }
    };
}

keys! {
    Backquote,
    Backslash,
    BracketLeft,
    BracketRight,
    Comma,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Equal,
    IntlBackslash,
    IntlRo,
    IntlYen,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Minus,
    Period,
    Quote,
    Semicolon,
    Slash,
    AltLeft,
    AltRight,
    Backspace,
    CapsLock,
    ContextMenu,
    ControlLeft,
    ControlRight,
    Enter,
    MetaLeft,
    MetaRight,
    ShiftLeft,
    ShiftRight,
    Space,
    Tab,
    Convert,
    KanaMode,
    NonConvert,
    Delete,
    End,
    Help,
    Home,
    Insert,
    PageDown,
    PageUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadBackspace,
    NumpadClear,
    NumpadClearEntry,
    NumpadComma,
    NumpadDecimal,
    NumpadDivide,
    NumpadEnter,
    NumpadEqual,
    NumpadMemoryAdd,
    NumpadMemoryClear,
    NumpadMemoryRecall,
    NumpadMemoryStore,
    NumpadMemorySubtract,
    NumpadMultiply,
    NumpadParenLeft,
    NumpadParenRight,
    NumpadSubtract,
    NumpadSeparator,
    NumpadUp,
    NumpadDown,
    NumpadRight,
    NumpadLeft,
    NumpadBegin,
    NumpadHome,
    NumpadEnd,
    NumpadInsert,
    NumpadDelete,
    NumpadPageUp,
    NumpadPageDown,
    Escape,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    F25,
    Fn,
    FnLock,
    PrintScreen,
    ScrollLock,
    Pause,
    BrowserBack,
    BrowserFavorites,
    BrowserForward,
    BrowserHome,
    BrowserRefresh,
    BrowserSearch,
    BrowserStop,
    Eject,
    LaunchApp1,
    LaunchApp2,
    LaunchMail,
    MediaPlayPause,
    MediaSelect,
    MediaStop,
    MediaTrackNext,
    MediaTrackPrevious,
    Power,
    Sleep,
    AudioVolumeDown,
    AudioVolumeMute,
    AudioVolumeUp,
    WakeUp,
    Copy,
    Cut,
    Paste,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slash_command_from_a_terminal_is_marked_too() {
        assert_eq!(from_terminal("t3", "push"), "[nerdr from t3] push");
        assert_eq!(
            from_terminal("t3", "/model sonnet"),
            "[nerdr from t3] /model sonnet"
        );
    }

    #[test]
    fn keys_are_named_as_in_the_browser() {
        let key: Key = serde_json::from_str("\"ArrowUp\"").unwrap();
        assert_eq!(key, Key::ArrowUp);
        assert_eq!(serde_json::to_string(&Key::KeyC).unwrap(), "\"KeyC\"");
        assert!(serde_json::from_str::<Key>("\"enter\"").is_err());
    }

    #[test]
    fn an_event_needs_only_what_it_says() {
        let e: InputEvent =
            serde_json::from_str(r#"{"type":"key","key":"Enter","mods":["shift"]}"#).unwrap();
        let InputEvent::Key(k) = e else { panic!() };
        assert_eq!(
            (k.key, k.mods, k.action),
            (Key::Enter, vec![Mod::Shift], KeyAction::Press)
        );
    }
}
