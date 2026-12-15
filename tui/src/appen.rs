//! `nerdr` uten argumenter: åpner nerdr-app, eller henter den fram om den kjører.

use std::env;
use std::io;
use std::process::{Command, Stdio};

/// `CFBundleIdentifier` fra `scripts/pakk-app.sh` og `scripts/app-dev.sh`.
const APPEN: &str = "io.github.nicolayro.nerdr";
const DEV: &str = "io.github.nicolayro.nerdr.dev";

pub fn åpne() -> io::Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(io::Error::other("nerdr-app finnes bare for macOS. Bruk nerdr --tui."));
    }
    // Et bygg fra kildekoden skal åpne «nerdr dev.app», som starter det samme
    // bygget, og ikke en nerdr.app som er installert ved siden av.
    let fra_kilden = env::current_exe()
        .ok()
        .and_then(|nerdr| nerdr.parent().map(|mappe| mappe.join("nerdr-app").is_file()))
        .unwrap_or(false);
    let ider: &[&str] = if fra_kilden { &[DEV, APPEN] } else { &[APPEN] };
    for id in ider {
        let åpnet = Command::new("open").args(["-b", id]).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        if åpnet.success() {
            return Ok(());
        }
    }
    Err(io::Error::other(if fra_kilden {
        "fant verken «nerdr dev.app» eller nerdr.app. Lag den første med scripts/app-dev.sh, eller bruk nerdr --tui."
    } else {
        "fant ikke nerdr.app. Installer nerdr på nytt, eller bruk nerdr --tui."
    }))
}
