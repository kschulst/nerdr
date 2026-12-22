//! Where nerdr keeps its own files.

use std::ffi::OsString;
use std::path::PathBuf;

/// A relative `XDG_DATA_HOME` is invalid by the specification.
pub fn data_dir() -> Option<PathBuf> {
    data_dir_in(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
}

/// `$XDG_CONFIG_HOME/nerdr`, else `~/.config/nerdr`, also on macOS, where
/// jetdiff and Neovim have theirs.
pub fn config_dir() -> Option<PathBuf> {
    xdg_dir(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME"), ".config")
}

/// The app's settings. The commands read the few that are about the Claudes they start.
pub fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("innstillinger"))
}

fn data_dir_in(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    xdg_dir(xdg, home, ".local/share")
}

fn xdg_dir(xdg: Option<OsString>, home: Option<OsString>, under_home: &str) -> Option<PathBuf> {
    let dir = xdg.map(PathBuf::from).filter(|p| p.is_absolute());
    let dir = dir.or_else(|| home.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(under_home)))?;
    Some(dir.join("nerdr"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_dir_is_under_xdg_data_home_else_under_home() {
        let s = |s: &str| Some(OsString::from(s));
        assert_eq!(data_dir_in(s("/data"), s("/h")), Some(PathBuf::from("/data/nerdr")));
        assert_eq!(data_dir_in(None, s("/h")), Some(PathBuf::from("/h/.local/share/nerdr")));
        assert_eq!(data_dir_in(s("relativ"), s("/h")), Some(PathBuf::from("/h/.local/share/nerdr")));
        assert_eq!(data_dir_in(None, s("")), None);
    }

    #[test]
    fn config_dir_is_under_xdg_config_home_else_under_dot_config() {
        let s = |s: &str| Some(OsString::from(s));
        assert_eq!(xdg_dir(s("/k"), s("/h"), ".config"), Some(PathBuf::from("/k/nerdr")));
        assert_eq!(xdg_dir(None, s("/h"), ".config"), Some(PathBuf::from("/h/.config/nerdr")));
    }
}
