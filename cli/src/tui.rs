//! `nerdr --tui`: TUI-et er en egen binær, `nerdr-tui`, så kommandoene kan
//! endres uten TUI-et og omvendt.

use std::env;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

const NAVN: &str = "nerdr-tui";

/// `exec`, så TUI-et får terminalen, signalene og exit-koden selv.
pub fn åpne() -> io::Result<()> {
    let mut kommando = Command::new(binær());
    // Uten `--kjerne` finner TUI-et kjernen selv, som før.
    if crate::kommandoer::ønsket_kjerne().is_some() {
        let kjerne = crate::kommandoer::kjernen()?;
        kommando.env("NERDR_CORE_SOCKET", kjerne.socket()).env("NERDR_CORE_SESSION", kjerne.id());
    }
    let feil = kommando.exec();
    Err(io::Error::other(format!("fikk ikke startet {NAVN}: {feil}")))
}

/// Den ved siden av `nerdr` først, som `nerdr-core`, så et bygg fra kildekoden
/// ikke starter en `nerdr-tui` som er installert et annet sted.
fn binær() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|nerdr| Some(nerdr.parent()?.join(NAVN)))
        .filter(|sti| sti.is_file())
        .unwrap_or_else(|| PathBuf::from(NAVN))
}
