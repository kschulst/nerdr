//! `nerdr` uten argumenter: åpner nerdr-app, eller henter den fram om den kjører.

use std::env;
use std::io;
use std::process::{Command, Stdio};

/// `CFBundleIdentifier` fra `scripts/pakk-app.sh` og `scripts/app-dev.sh`.
const APPEN: &str = "io.github.nicolayro.nerdr";
const DEV: &str = "io.github.nicolayro.nerdr.dev";

pub fn åpne() -> io::Result<()> {
    if !cfg!(target_os = "macos") {
        return åpne_binæren();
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

/// Uten bundle starter vi `nerdr-app` ved siden av `nerdr`, løsrevet så appen
/// overlever terminalen den ble startet fra.
fn åpne_binæren() -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    let ved_siden = env::current_exe()?.parent().map(|mappe| mappe.join("nerdr-app"));
    let program = ved_siden.filter(|sti| sti.is_file()).unwrap_or_else(|| "nerdr-app".into());
    Command::new(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| io::Error::other(format!("fant ikke nerdr-app ({e}). Installer nerdr på nytt, eller bruk nerdr --tui.")))
}
