//! nerdr's own keys, in one table for each platform. The help and the key labels in the
//! window are made from the tables, so a key is changed here and nowhere else.
//!
//! On Linux the desktop takes most Super keys, so nerdr's own keys are on Alt, where Cmd is
//! on a Mac keyboard. Keys that Linux terminals have too, like copy, are on Ctrl+Shift as
//! there. An Alt key that is not in the table goes on to the terminal as Meta.

use std::sync::LazyLock;

use gpui::{Keystroke, Modifiers};

use crate::terminal::Dir;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Sessions,
    New,
    Task,
    Resume,
    Shell,
    Close,
    Diff,
    Go(Dir),
    Card(usize),
    ToggleList,
    Zoom,
    Bigger,
    Smaller,
    ResetSize,
    Color,
    Replies,
    Settings,
    Help,
    Copy,
    Paste,
    Quit,
}

use Command::*;

/// The first key of a command is the one the help and the labels show.
type Table = &'static [(&'static str, Command)];

const MAC: Table = &[
    ("cmd-e", Sessions),
    ("cmd-n", New),
    ("cmd-shift-n", Task),
    ("cmd-r", Resume),
    ("cmd-t", Shell),
    ("cmd-w", Close),
    ("cmd-d", Diff),
    ("cmd-h", Go(Dir::Left)),
    ("cmd-j", Go(Dir::Down)),
    ("cmd-k", Go(Dir::Up)),
    ("cmd-l", Go(Dir::Right)),
    ("cmd-left", Go(Dir::Left)),
    ("cmd-down", Go(Dir::Down)),
    ("cmd-up", Go(Dir::Up)),
    ("cmd-right", Go(Dir::Right)),
    ("cmd-1", Card(0)),
    ("cmd-2", Card(1)),
    ("cmd-3", Card(2)),
    ("cmd-4", Card(3)),
    ("cmd-5", Card(4)),
    ("cmd-6", Card(5)),
    ("cmd-7", Card(6)),
    ("cmd-8", Card(7)),
    ("cmd-9", Card(8)),
    ("cmd-s", ToggleList),
    ("cmd-enter", Zoom),
    // As in Ghostty.
    ("cmd-shift-enter", Zoom),
    ("cmd-+", Bigger),
    ("cmd-shift-+", Bigger),
    ("cmd-=", Bigger),
    ("cmd-shift-=", Bigger),
    ("cmd--", Smaller),
    ("cmd-0", ResetSize),
    ("cmd-g", Color),
    ("cmd-i", Replies),
    ("cmd-,", Settings),
    ("cmd-?", Help),
    ("cmd-shift-?", Help),
    ("cmd-shift-/", Help),
    ("cmd-c", Copy),
    ("cmd-v", Paste),
    ("cmd-q", Quit),
];

const LINUX: Table = &[
    ("alt-e", Sessions),
    ("alt-n", New),
    ("alt-shift-n", Task),
    ("alt-r", Resume),
    ("ctrl-shift-t", Shell),
    ("ctrl-shift-w", Close),
    ("alt-d", Diff),
    ("alt-h", Go(Dir::Left)),
    ("alt-j", Go(Dir::Down)),
    ("alt-k", Go(Dir::Up)),
    ("alt-l", Go(Dir::Right)),
    ("alt-left", Go(Dir::Left)),
    ("alt-down", Go(Dir::Down)),
    ("alt-up", Go(Dir::Up)),
    ("alt-right", Go(Dir::Right)),
    ("alt-1", Card(0)),
    ("alt-2", Card(1)),
    ("alt-3", Card(2)),
    ("alt-4", Card(3)),
    ("alt-5", Card(4)),
    ("alt-6", Card(5)),
    ("alt-7", Card(6)),
    ("alt-8", Card(7)),
    ("alt-9", Card(8)),
    ("alt-s", ToggleList),
    // Alt+Enter is a new line in Claude Code.
    ("ctrl-shift-enter", Zoom),
    ("ctrl-+", Bigger),
    ("ctrl-shift-+", Bigger),
    ("ctrl-=", Bigger),
    ("ctrl-shift-=", Bigger),
    ("ctrl--", Smaller),
    ("ctrl-0", ResetSize),
    ("alt-g", Color),
    ("alt-i", Replies),
    ("ctrl-,", Settings),
    ("alt-?", Help),
    ("alt-shift-?", Help),
    ("alt-shift-/", Help),
    ("ctrl-shift-c", Copy),
    ("ctrl-shift-v", Paste),
    ("ctrl-shift-q", Quit),
];

const MACOS: bool = cfg!(target_os = "macos");

fn table() -> Table {
    if MACOS { MAC } else { LINUX }
}

static BINDINGS: LazyLock<Vec<(Keystroke, Command)>> = LazyLock::new(|| parse(table()));

fn parse(table: Table) -> Vec<(Keystroke, Command)> {
    table.iter().map(|&(s, c)| (Keystroke::parse(s).unwrap_or_else(|_| panic!("{s} is not a key")), c)).collect()
}

/// The arrows have the Fn flag on macOS, and no key here uses Fn.
fn same_modifiers(a: &Modifiers, b: &Modifiers) -> bool {
    a.control == b.control && a.alt == b.alt && a.shift == b.shift && a.platform == b.platform
}

fn find(bindings: &[(Keystroke, Command)], k: &Keystroke) -> Option<Command> {
    bindings.iter().find(|(b, _)| b.key == k.key && same_modifiers(&b.modifiers, &k.modifiers)).map(|&(_, c)| c)
}

pub fn command(k: &Keystroke) -> Option<Command> {
    find(&BINDINGS, k)
}

/// Cmd keys that are not nerdr's are kept from the terminal, as in other Mac terminals.
pub fn swallowed(m: &Modifiers) -> bool {
    MACOS && m.platform
}

/// The list has the keys as long as this is held, as the app switcher in macOS.
pub fn holds_list(m: &Modifiers) -> bool {
    if MACOS { m.platform } else { m.alt }
}

/// Only the modifier the list is held with, so any other key leaves it.
pub fn only_list(m: &Modifiers) -> bool {
    same_modifiers(m, &Modifiers { platform: MACOS, alt: !MACOS, ..Modifiers::default() })
}

pub fn opens_links(m: &Modifiers) -> bool {
    if MACOS { m.platform } else { m.control }
}

pub fn link_chips() -> &'static [&'static str] {
    if MACOS { &["⌘", "klikk"] } else { &["Ctrl", "klikk"] }
}

struct Shown {
    command: Command,
    chips: Vec<&'static str>,
    label: String,
}

static SHOWN: LazyLock<Vec<Shown>> = LazyLock::new(|| shown(&BINDINGS, MACOS));

fn shown(bindings: &[(Keystroke, Command)], macos: bool) -> Vec<Shown> {
    let mut out: Vec<Shown> = Vec::new();
    for (k, c) in bindings {
        if out.iter().any(|s| s.command == *c) {
            continue;
        }
        let chips = chips(k, macos);
        let label = if macos { chips.concat() } else { chips.join("+") };
        out.push(Shown { command: *c, chips, label });
    }
    out
}

fn chips(k: &Keystroke, macos: bool) -> Vec<&'static str> {
    let m = &k.modifiers;
    let mods: [(bool, &str, &str); 4] = [
        (m.platform, "⌘", "Super"),
        (m.control, "⌃", "Ctrl"),
        (m.alt, "⌥", "Alt"),
        (m.shift, "⇧", "Shift"),
    ];
    let mut chips: Vec<&'static str> = mods.iter().filter(|(on, ..)| *on).map(|&(_, mac, linux)| if macos { mac } else { linux }).collect();
    chips.push(key_chip(&k.key));
    chips
}

fn key_chip(key: &str) -> &'static str {
    const LETTERS: [&str; 26] =
        ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z"];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    match key {
        "enter" => "⏎",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "-" => "−",
        "+" => "+",
        "=" => "=",
        "," => ",",
        "?" => "?",
        "/" => "/",
        _ => match key.as_bytes() {
            [b @ b'a'..=b'z'] => LETTERS[(b - b'a') as usize],
            [b @ b'0'..=b'9'] => DIGITS[(b - b'0') as usize],
            _ => "?",
        },
    }
}

fn get(c: Command) -> &'static Shown {
    SHOWN.iter().find(|s| s.command == c).unwrap_or_else(|| panic!("{c:?} has no key"))
}

/// The keys of a command as chips: ⌘ and E, or Alt and E.
pub fn keys(c: Command) -> &'static [&'static str] {
    &get(c).chips
}

/// The modifiers of a command without the key, for a row in the help with a group of keys.
pub fn modifiers(c: Command) -> &'static [&'static str] {
    let chips = &get(c).chips;
    &chips[..chips.len() - 1]
}

/// The keys of a command as one label: ⌘E, or Alt+E.
pub fn label(c: Command) -> &'static str {
    &get(c).label
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: [Command; 23] = [
        Sessions,
        New,
        Task,
        Resume,
        Shell,
        Close,
        Diff,
        Go(Dir::Left),
        Go(Dir::Down),
        Go(Dir::Up),
        Go(Dir::Right),
        Card(0),
        Card(8),
        ToggleList,
        Zoom,
        Bigger,
        Smaller,
        ResetSize,
        Color,
        Replies,
        Settings,
        Help,
        Copy,
    ];

    fn key(s: &'static str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn both_tables_have_every_command_and_no_key_twice() {
        for table in [MAC, LINUX] {
            let bindings = parse(table);
            for c in COMMANDS.iter().chain(&[Paste, Quit]) {
                assert!(bindings.iter().any(|(_, b)| b == c), "{c:?}");
            }
            for (k, _) in &bindings {
                let n = bindings.iter().filter(|(b, _)| b.key == k.key && same_modifiers(&b.modifiers, &k.modifiers)).count();
                assert_eq!(n, 1, "{k:?} is there twice");
            }
        }
    }

    #[test]
    fn on_linux_alt_keys_that_are_not_nerdrs_go_to_the_terminal() {
        let linux = parse(LINUX);
        assert_eq!(find(&linux, &key("alt-n")), Some(New));
        assert_eq!(find(&linux, &key("ctrl-shift-c")), Some(Copy));
        assert_eq!(find(&linux, &key("alt-b")), None);
        assert_eq!(find(&linux, &key("alt-c")), None);
        assert_eq!(find(&linux, &key("alt-enter")), None);
        assert_eq!(find(&linux, &key("cmd-n")), None);
    }

    #[test]
    fn shift_is_its_own_key_but_fn_is_not() {
        let mac = parse(MAC);
        assert_eq!(find(&mac, &key("cmd-shift-n")), Some(Task));
        assert_eq!(find(&mac, &key("cmd-shift-h")), None);
        assert_eq!(find(&mac, &key("cmd-fn-up")), Some(Go(Dir::Up)));
    }

    #[test]
    fn the_labels_are_written_as_on_each_platform() {
        let label = |table, macos, c| shown(&parse(table), macos).into_iter().find(|s| s.command == c).unwrap();
        assert_eq!(label(MAC, true, Task).label, "⌘⇧N");
        assert_eq!(label(LINUX, false, Task).label, "Alt+Shift+N");
        assert_eq!(label(LINUX, false, Copy).chips, ["Ctrl", "Shift", "C"]);
        assert_eq!(label(LINUX, false, Zoom).chips, ["Ctrl", "Shift", "⏎"]);
    }
}
