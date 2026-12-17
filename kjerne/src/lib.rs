//! Kjernen i nerdr: tilkoblingen til nerdr-core, terminalene og Claude-ene som
//! kjører i dem. Vet ikke hvordan noe vises, så en annen klient kan bygges på
//! den samme kjernen.

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub mod agent;
pub mod git;
pub mod grupper;
pub mod kobling;
pub mod merke;
pub mod ny;
pub mod oppdatering;
pub mod prefiks;
pub mod register;
pub mod rydd;
pub mod samtaler;
pub mod start;
pub mod tekst;
pub mod terminaler;

/// Millisekunder siden 1970, som tidene Claude Code og kjernen melder.
pub fn ms(tid: SystemTime) -> u64 {
    tid.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn nå_ms() -> u64 {
    ms(SystemTime::now())
}

/// Samme katalog som Claude Code bruker: `$CLAUDE_CONFIG_DIR`, ellers `~/.claude`.
pub fn konfigkatalog() -> PathBuf {
    env::var("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env::var("HOME").unwrap_or_default()).join(".claude"))
}

/// Mappa nerdr lagrer egne filer i. En relativ `XDG_DATA_HOME` er ugyldig
/// etter spesifikasjonen.
pub fn datamappe() -> Option<PathBuf> {
    datamappe_i(env::var_os("XDG_DATA_HOME"), env::var_os("HOME"))
}

/// Innstillingene, der jetdiff og Neovim har sine: `$XDG_CONFIG_HOME/nerdr`, ellers
/// `~/.config/nerdr`, også på macOS.
pub fn konfigmappe() -> Option<PathBuf> {
    xdg_mappe(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"), ".config")
}

fn datamappe_i(xdg: Option<OsString>, hjem: Option<OsString>) -> Option<PathBuf> {
    xdg_mappe(xdg, hjem, ".local/share")
}

fn xdg_mappe(xdg: Option<OsString>, hjem: Option<OsString>, under_hjem: &str) -> Option<PathBuf> {
    let data = xdg.map(PathBuf::from).filter(|p| p.is_absolute());
    let data = data.or_else(|| hjem.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(under_hjem)))?;
    Some(data.join("nerdr"))
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn datamappa_er_under_xdg_data_home_ellers_under_hjemmemappa() {
        let s = |s: &str| Some(OsString::from(s));
        assert_eq!(datamappe_i(s("/data"), s("/h")), Some(PathBuf::from("/data/nerdr")));
        assert_eq!(datamappe_i(None, s("/h")), Some(PathBuf::from("/h/.local/share/nerdr")));
        assert_eq!(datamappe_i(s("relativ"), s("/h")), Some(PathBuf::from("/h/.local/share/nerdr")));
        assert_eq!(datamappe_i(None, s("")), None);
    }

    #[test]
    fn konfigmappa_er_under_xdg_config_home_ellers_under_dot_config() {
        let s = |s: &str| Some(OsString::from(s));
        assert_eq!(xdg_mappe(s("/k"), s("/h"), ".config"), Some(PathBuf::from("/k/nerdr")));
        assert_eq!(xdg_mappe(None, s("/h"), ".config"), Some(PathBuf::from("/h/.config/nerdr")));
    }
}
