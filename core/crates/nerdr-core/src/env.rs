use std::collections::BTreeMap;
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
    "NERDR_CORE",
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

/// A client's environment describes the terminal the client runs in, as the core's did when it started.
pub fn from_client(env: BTreeMap<String, String>) -> Result<Vec<(String, String)>, String> {
    for (name, value) in &env {
        if name.is_empty() || name.contains(['=', '\0']) || value.contains('\0') {
            return Err(format!(
                "env variable {name:?} has an empty name, or an '=' or NUL byte where it cannot"
            ));
        }
    }
    Ok(env
        .into_iter()
        .filter(|(name, _)| !removed(OsStr::new(name)))
        .collect())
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
            "NERDR_CORE",
        ] {
            assert!(removed(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn a_clients_environment_loses_the_same_variables() {
        let env = BTreeMap::from([
            ("PATH".to_string(), "/client/bin".to_string()),
            ("TMUX".to_string(), "x".to_string()),
            ("CLAUDE_CODE_CHILD_SESSION".to_string(), "1".to_string()),
            ("NERDR_CORE_SOCKET".to_string(), "/elsewhere".to_string()),
        ]);
        assert_eq!(
            from_client(env).unwrap(),
            [("PATH".to_string(), "/client/bin".to_string())]
        );
    }

    #[test]
    fn a_name_or_value_the_os_cannot_take_is_refused() {
        for (name, value) in [("", "x"), ("A=B", "x"), ("A\0", "x"), ("A", "x\0y")] {
            let env = BTreeMap::from([(name.to_string(), value.to_string())]);
            assert!(from_client(env).is_err(), "{name:?}={value:?}");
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
