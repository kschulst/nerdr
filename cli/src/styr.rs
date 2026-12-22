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
use nerdr_core_protocol::input::{InputEvent, InputParams, Key, KeyAction, KeyEvent, from_terminal};
use nerdr_core_protocol::terminal::{ReadParams, ReadResult, State, Terminal as CoreTerminal, WaitParams};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use serde_json::json;

use crate::kommandoer::{kjernefeil, koble, roster_fra, skriv};

pub const TIDSGRENSE: Duration = Duration::from_secs(600);
/// Hvor lenge svaret kan komme i fila etter at Claude Code har meldt at turen er over, når
/// meldingen ikke kan kjennes igjen.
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

/// Til svaret på din siste melding er skrevet, og skriver det. Er det alt skrevet, svarer
/// den med en gang. Står meldingen i kø hos Claude-en, venter den til den er besvart.
pub fn vent(id: &str, tidsgrense: Duration) -> io::Result<()> {
    let (mut c, roster, claude_code) = kjerne_og_lista()?;
    finn(&roster, id)?;
    let fra = avsender()?;
    let frist = Instant::now() + tidsgrense;
    let mut fil = None;
    let mut lest_hele = false;
    let mut klar_siden = None;
    loop {
        let status = match c.request("terminal.wait", json!(etter_meldingen(id))) {
            Ok(svar) => serde_json::from_value::<CoreTerminal>(svar).map_err(io::Error::other)?.status,
            // Tilstanden er fra før meldingen.
            Err(Error::Rpc(e)) if e.data.kind == ErrorKind::Timeout => None,
            Err(Error::Rpc(e)) if e.data.kind == ErrorKind::Exited => return Err(avsluttet(id)),
            Err(e) => return Err(kjernefeil(e)),
        };
        match status.as_ref().and_then(ClaudeState::of) {
            Some(ClaudeState::Asking) => return skriv(&format!("{id} spør om noe. Skjermen:\n\n{}", skjermen(&mut c, id, None)?)),
            Some(ClaudeState::Failed) => return skriv(&format!("{id} feilet. Skjermen:\n\n{}", skjermen(&mut c, id, None)?)),
            Some(ClaudeState::Ready) => {
                if fil.is_none() {
                    let roster = roster_fra(&mut c, &claude_code)?;
                    fil = roster.registered(&TerminalId::from(id)).and_then(|r| claude_code.transcript(&r.conversation));
                }
                let Some(fil) = &fil else {
                    return skriv(&format!("{id} er klar. Fant ikke samtalen, så her er skjermen:\n\n{}", skjermen(&mut c, id, None)?));
                };
                let skrevet = turn_written(fil, fra.as_deref(), !lest_hele);
                lest_hele = true;
                // Uten avsender kan ikke meldingen kjennes igjen, og et format som er endret, skal ikke gi evig venting.
                let klar_lenge = klar_siden.get_or_insert_with(Instant::now).elapsed() >= SKRIVETID;
                if skrevet || (fra.is_none() && klar_lenge) {
                    return match last_answer(fil) {
                        Some(svar) => skriv(&format!("{id} er klar. Svaret:\n\n{}\n", svar.trim())),
                        None => skriv(&format!("{id} er klar. Fant ikke svaret, så her er skjermen:\n\n{}", skjermen(&mut c, id, None)?)),
                    };
                }
            }
            Some(ClaudeState::Working) | None => klar_siden = None,
        }
        if Instant::now() >= frist {
            return Err(io::Error::other(format!("{id} var ikke ferdig etter {} s", tidsgrense.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Alle tilstandene, så kjernen svarer på den første som kom etter meldingen, eller
/// med en gang med `Timeout` hvis den er fra før.
fn etter_meldingen(id: &str) -> WaitParams {
    let alle = vec![State::Idle, State::Working, State::Done, State::Blocked, State::Error];
    WaitParams { id: id.into(), status: alle, timeout_ms: Some(0), since_input: true }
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
