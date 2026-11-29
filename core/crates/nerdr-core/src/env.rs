use std::ffi::{OsStr, OsString};

const REMOVED: &[&str] = &[
    "CLAUDECODE",
    "TMUX",
    "TMUX_PANE",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "COLORFGBG",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "TERM_SESSION_ID",
    "TERM_FEATURES",
    "TERMINFO_DIRS",
    "__CFBundleIdentifier",
    "CLAUDE_PID",
    "AI_AGENT",
];

const REMOVED_PREFIXES: &[&str] = &[
    "CLAUDE_CODE_",
    "KITTY_",
    "ITERM_",
    "WEZTERM_",
    "GHOSTTY_",
    "NERDR_CORE_",
];

pub fn removed(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    REMOVED.contains(&name) || REMOVED_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Must run before any thread starts: `remove_var` is not safe against
/// concurrent reads of the environment.
pub fn clean() -> Vec<OsString> {
    let names: Vec<OsString> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| removed(k))
        .collect();
    for name in &names {
        std::env::remove_var(name);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_describing_the_starting_place_are_removed() {
        for name in [
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
            "TMUX",
            "TMUX_PANE",
            "TERM_PROGRAM",
            "KITTY_WINDOW_ID",
            "GHOSTTY_RESOURCES_DIR",
            "NERDR_CORE_SESSION",
            "COLORFGBG",
            "LC_TERMINAL",
            "LC_TERMINAL_VERSION",
            "TERM_SESSION_ID",
            "TERM_FEATURES",
            "TERMINFO_DIRS",
            "__CFBundleIdentifier",
            "CLAUDE_PID",
            "AI_AGENT",
        ] {
            assert!(removed(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn everything_else_is_kept() {
        for name in [
            "PATH",
            "HOME",
            "TERM",
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_EFFORT",
            "CLAUDE_TEAM_NAME",
            "LC_ALL",
            "TERMINFO",
            "TMUXINATOR_CONFIG",
        ] {
            assert!(!removed(OsStr::new(name)), "{name}");
        }
    }
}
