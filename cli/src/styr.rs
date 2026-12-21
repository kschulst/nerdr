//! `les`, `send` og `vent`: det en Claude trenger for å snakke med en annen Claude i kjernen.

use std::env;
use std::io;
use std::time::{Duration, Instant};

use nerdr_client::agent::{Claude, ClaudeState};
use nerdr_client::claude_code::{ClaudeCode, last_answer, turn_written};
use nerdr_client::id::TerminalId;
use nerdr_client::link::IfDown;
use nerdr_client::roster::Roster;
use nerdr_client::terminal::Terminal;
use nerdr_core_protocol::events::StatusEvent;
use nerdr_core_protocol::input::{InputEvent, InputParams, Key, KeyAction, KeyEvent, from_terminal};
use nerdr_core_protocol::terminal::{IdParams, ReadParams, ReadResult, State, Status, Terminal as CoreTerminal, WaitParams};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use serde_json::json;

use crate::kommandoer::{kjernefeil, koble, roster_fra, skriv};

pub const TIDSGRENSE: Duration = Duration::from_secs(600);
/// Hvor lenge svaret kan komme i fila etter at Claude Code har meldt at turen er over.
const SKRIVETID: Duration = Duration::from_secs(5);

pub fn les(id: &str, linjer: Option<u32>) -> io::Result<()> {
    let (mut c, roster, _) = kjerne_og_lista()?;
    finn(&roster, id)?;
    skriv(&skjermen(&mut c, id, linjer)?)
}

pub fn send(id: &str, tekst: &str) -> io::Result<()> {
    if tekst.trim().is_empty() {
        return Err(io::Error::other("teksten er tom"));
    }
    let fra = avsender()?;
    if fra.as_deref() == Some(id) {
        return Err(io::Error::other(format!("{id} er din egen terminal")));
    }
    let (mut c, roster, _) = kjerne_og_lista()?;
    let t = finn(&roster, id)?;
    // I et spørsmål ville Enter valgt det som er markert, ofte Ja.
    if tilstand(&roster, t) == Some(ClaudeState::Asking) {
        return Err(io::Error::other(format!(
            "{id} spør om noe, og teksten ville blitt svaret. Si fra til brukeren, eller se spørsmålet med `nerdr les {id}`."
        )));
    }
    let text = fra.map_or_else(|| tekst.to_string(), |fra| from_terminal(&fra, tekst));
    let enter = KeyEvent { key: Key::Enter, mods: Vec::new(), action: KeyAction::Press, text: None, unshifted: None };
    let events = vec![InputEvent::Paste { text, allow_unsafe: true }, InputEvent::Key(enter)];
    c.request("terminal.input", json!(InputParams { id: id.into(), events })).map_err(kjernefeil)?;
    skriv(&format!("Sendt til {id}. `nerdr vent {id}` venter på svaret.\n"))
}

/// Til turen er over, og skriver svaret. Er den alt over, svarer den med en gang.
pub fn vent(id: &str, tidsgrense: Duration) -> io::Result<()> {
    let (mut c, roster, claude_code) = kjerne_og_lista()?;
    finn(&roster, id)?;
    let frist = Instant::now() + tidsgrense;
    // Først, så ingen tilstand faller mellom sjekken under og hendelsene.
    c.request("events.subscribe", json!({})).map_err(kjernefeil)?;
    let mut status = match c.request("terminal.wait", json!(etter_meldingen(id))) {
        Ok(svar) => serde_json::from_value::<CoreTerminal>(svar).map_err(io::Error::other)?.status,
        // Tilstanden er fra før meldingen.
        Err(Error::Rpc(e)) if e.data.kind == ErrorKind::Timeout => None,
        Err(Error::Rpc(e)) if e.data.kind == ErrorKind::Exited => return Err(avsluttet(id)),
        Err(e) => return Err(kjernefeil(e)),
    };
    while !ferdig(status.as_ref()) {
        if Instant::now() >= frist {
            return Err(io::Error::other(format!("{id} var ikke ferdig etter {} s", tidsgrense.as_secs())));
        }
        match c.notification() {
            Ok(n) if n.method == "events.status" => {
                let hendelse: StatusEvent = serde_json::from_value(n.params).map_err(io::Error::other)?;
                if hendelse.id == id {
                    status = hendelse.status;
                }
            }
            Ok(n) if n.method == "events.exited" || n.method == "events.removed" => {
                if serde_json::from_value::<IdParams>(n.params).is_ok_and(|p| p.id == id) {
                    return Err(avsluttet(id));
                }
            }
            Ok(_) => {}
            // Lesingen har en tidsgrense, så fristen over sjekkes jevnlig.
            Err(Error::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(kjernefeil(e)),
        }
    }

    let tilstand = status.as_ref().and_then(ClaudeState::of);
    if tilstand != Some(ClaudeState::Ready) {
        let hva = if tilstand == Some(ClaudeState::Asking) { "spør om noe" } else { "feilet" };
        return skriv(&format!("{id} {hva}. Skjermen:\n\n{}", skjermen(&mut c, id, None)?));
    }
    // Registeret kan ha kommet etter at Claude-en startet, så lista leses på nytt.
    let roster = roster_fra(&mut c, &claude_code)?;
    let fil = roster.registered(&TerminalId::from(id)).and_then(|r| claude_code.transcript(&r.conversation));
    let svar = fil.and_then(|fil| {
        let frist = Instant::now() + SKRIVETID;
        while !turn_written(&fil) && Instant::now() < frist {
            std::thread::sleep(Duration::from_millis(100));
        }
        last_answer(&fil)
    });
    match svar {
        Some(svar) => skriv(&format!("{id} er klar. Svaret:\n\n{}\n", svar.trim())),
        None => skriv(&format!("{id} er klar. Fant ikke samtalen, så her er skjermen:\n\n{}", skjermen(&mut c, id, None)?)),
    }
}

/// Alle tilstandene, så kjernen svarer på den første som kom etter meldingen, eller
/// med en gang med `Timeout` hvis den er fra før.
fn etter_meldingen(id: &str) -> WaitParams {
    let alle = vec![State::Idle, State::Working, State::Done, State::Blocked, State::Error];
    WaitParams { id: id.into(), status: alle, timeout_ms: Some(0), since_input: true }
}

/// Når bare bakgrunnsjobber går, melder Claude Code at den jobber, men turen er over.
fn ferdig(status: Option<&Status>) -> bool {
    status.and_then(ClaudeState::of).is_some_and(|t| t != ClaudeState::Working)
}

/// Terminalen du er i, når du sender i kjernen den kjører i. Id-ene gjelder bare i én kjerne.
fn avsender() -> io::Result<Option<String>> {
    let Some(fra) = env::var("NERDR_CORE_TERMINAL").ok().filter(|t| !t.is_empty()) else { return Ok(None) };
    let din = env::var_os("NERDR_CORE_SOCKET").filter(|s| !s.is_empty());
    let valgt = crate::kommandoer::kjernen()?;
    Ok((din.as_deref() == Some(valgt.socket().as_os_str())).then_some(fra))
}

fn kjerne_og_lista() -> io::Result<(Connection, Roster, ClaudeCode)> {
    let mut c = koble(IfDown::Leave)?.ok_or_else(|| io::Error::other("kjernen kjører ikke"))?;
    let claude_code = ClaudeCode::from_env();
    let roster = roster_fra(&mut c, &claude_code)?;
    Ok((c, roster, claude_code))
}

fn finn<'a>(roster: &'a Roster, id: &str) -> io::Result<&'a Terminal> {
    let t = roster
        .get(&TerminalId::from(id))
        .ok_or_else(|| io::Error::other(format!("fant ingen terminal {id}. `nerdr liste` viser Claude-ene.")))?;
    if t.exit().is_some() {
        return Err(avsluttet(id));
    }
    Ok(t)
}

fn tilstand(roster: &Roster, t: &Terminal) -> Option<ClaudeState> {
    Claude::of(t, roster.registered(&t.id)).state
}

fn avsluttet(id: &str) -> io::Error {
    io::Error::other(format!("{id} har avsluttet"))
}

fn skjermen(c: &mut Connection, id: &str, linjer: Option<u32>) -> io::Result<String> {
    let svar = c.request("terminal.read", json!(ReadParams { id: id.into(), lines: linjer })).map_err(kjernefeil)?;
    let mut tekst = serde_json::from_value::<ReadResult>(svar).map_err(io::Error::other)?.text;
    if !tekst.ends_with('\n') {
        tekst.push('\n');
    }
    Ok(tekst)
}

#[cfg(test)]
mod tester {
    use super::*;

    fn status(state: State, message: Option<&str>) -> Status {
        Status { state, kind: None, message: message.map(str::to_string), title: None, app: None, changed: 1 }
    }

    #[test]
    fn turen_er_over_når_claude_er_klar_spør_feiler_eller_bare_har_bakgrunnsjobber() {
        assert!(ferdig(Some(&status(State::Idle, None))));
        assert!(ferdig(Some(&status(State::Done, None))));
        assert!(ferdig(Some(&status(State::Blocked, None))));
        assert!(ferdig(Some(&status(State::Error, None))));
        assert!(ferdig(Some(&status(State::Working, Some("2 shells still running")))));
        assert!(!ferdig(Some(&status(State::Working, None))));
        assert!(!ferdig(Some(&status(State::Other, None))));
        assert!(!ferdig(None));
    }
}
