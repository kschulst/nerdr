mod app;
mod bokser;
mod handlinger;
mod hjelp;
mod historikk;
mod kopimodus;
mod markering;
mod bruk;
mod grupper;
mod omverden;
mod palett;
mod popup;
mod prefiks;
mod sokefelt;
mod taster;
#[cfg(test)]
mod tester;
mod tegn;
mod innstillinger;
mod utseende;
mod velger;

use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::Arc;
use std::{env, io, thread};

use app::App;
use historikk::Historikk;
use kopimodus::Kopimodus;
use markering::Markering;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::id::TerminalId;
use nerdr_client::link::{self, ConnectError, Link};
use nerdr_client::search::Found;
use nerdr_core_protocol::screen::Screen;
use omverden::{Kjerne, Melding};
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event,
};
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::execute;

enum Hendelse {
    Kjerne(Melding),
    Term(Event),
    /// Det velgeren har lest i en egen tråd.
    Velger(Arc<AtomicBool>, Found),
}

/// Hva svaret på et kall til kjernen gjelder, etter id-en kallet fikk.
enum Svar {
    /// Lista over terminalene, og så kommer hendelsene.
    Abonnert,
    /// Svaret er terminalen som ble startet. `events.started` kan komme før eller etter.
    Startet,
    /// Svaret er en ny skallterminal i sesjonen, som nerdr går inn i.
    NyFane,
    /// Svaret er sesjonen med det nye navnet, eller `name_taken`.
    NyttNavn,
    /// Innlimingen kjernen kan ha avvist som `unsafe_paste`.
    Limt { id: TerminalId, tekst: String },
    /// Radene over skjermen til terminalen `id`.
    Historikk { id: TerminalId },
    Ingenting,
}

/// Det nerdr spør om i en popup. `ja` er navnet på knappen som svarer `y`.
struct Spørsmål {
    spørsmål: &'static str,
    hva: String,
    ja: &'static str,
    svar: Ja,
}

/// Det som skjer når du svarer `y`.
enum Ja {
    /// Terminalene som stoppes.
    Stopp(Vec<TerminalId>),
    /// Teksten kjernen ikke ville ha før den var godkjent, til terminalen.
    LimInn { id: TerminalId, tekst: String },
}

/// Om tastene går til lista eller til den aktive panen i vinduet som vises.
#[derive(Clone, Copy, PartialEq)]
enum Fokus {
    Liste,
    Pane,
}

/// Det nerdr vet om terminalen som vises. Byttes den, er alt her gammelt, så
/// hele structen nullstilles samlet.
#[derive(Default)]
struct AktivPane {
    /// Skjermen slik kjernen har sendt den, med markøren og det programmet har
    /// bedt om.
    skjerm: Screen,
    /// Radene over skjermen, hentet etter hvert som du ruller opp.
    historikk: Historikk,
    /// Hvor mange rader visningen er rullet opp. 0 er bunnen, slik panen står.
    rull: u32,
    /// Det du drar over med musen.
    markering: Option<Markering>,
    kopimodus: Option<Kopimodus>,
}

fn main() {
    match env::args().nth(1).as_deref() {
        None => {}
        Some("-h" | "--help") => {
            print!("{}", bruk::tekst());
            return;
        }
        Some(_) => {
            eprintln!("bruk: nerdr-tui, eller nerdr --tui");
            std::process::exit(2);
        }
    }
    if let Err(feil) = kjør() {
        eprintln!("nerdr: {feil}");
        std::process::exit(1);
    }
}

fn kjør() -> io::Result<()> {
    if env::var_os("NERDR_CORE_TERMINAL").is_some() {
        return Err(io::Error::other("du er allerede inne i nerdr."));
    }
    tegn::bruk_farger(palett::les());
    let (link, meldinger) = link::connect(&link::Core::from_env()?).map_err(norsk_feil)?;
    let versjonsbeskjed = versjonsbeskjed(&link);
    let claude_code = ClaudeCode::from_env();
    let kjerne = Kjerne::ny(link, claude_code);
    let (tx, rx) = mpsc::channel();
    let kjerne_tx = tx.clone();
    thread::spawn(move || {
        while let Ok(melding) = meldinger.recv() {
            if kjerne_tx.send(Hendelse::Kjerne(omverden::melding(melding))).is_err() {
                break;
            }
        }
    });
    let prosjekter_tx = tx.clone();
    thread::spawn(move || {
        while let Ok(e) = event::read() {
            if tx.send(Hendelse::Term(e)).is_err() {
                break;
            }
        }
    });

    let mut terminal = ratatui::init();
    execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste, EnableFocusChange)?;
    let mut app = App::ny(Box::new(kjerne), prosjekter_tx);
    if let Some(tekst) = versjonsbeskjed {
        app.beskjed(tekst);
    }
    let res = app.løkke(&mut terminal, &rx);
    let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste, DisableFocusChange, SetCursorStyle::DefaultUserShape);
    ratatui::restore();

    res?;
    match app.ferdig {
        Some(grunn) if !grunn.is_empty() => Err(io::Error::other(grunn)),
        _ => Ok(()),
    }
}


/// En kjerne som kjører, står igjen når nerdr oppdateres, og noe nytt kan feile
/// mot den til den er byttet.
fn versjonsbeskjed(link: &Link) -> Option<String> {
    let v = link.version_mismatch()?;
    Some(format!("Kjernen er {}, og nerdr har {}. Kjør nerdr oppgrader.", v.core, v.bundled))
}

fn norsk_feil(feil: ConnectError) -> io::Error {
    match feil {
        ConnectError::CoreNotRunnable { binary, source } => io::Error::new(
            source.kind(),
            format!("Fant ikke eller kunne ikke starte {}: {source}", binary.display()),
        ),
        ConnectError::CoreFailed { message, .. } if !message.is_empty() => io::Error::other(message),
        ConnectError::CoreFailed { binary, status, .. } => io::Error::other(format!("{} avsluttet med {status}", binary.display())),
        ConnectError::CoreDidNotStart => io::Error::other("kjernen startet ikke"),
        ConnectError::HelloFailed(feil) => io::Error::other(format!("hello mot kjernen feilet: {feil}")),
        ConnectError::Io(feil) => feil,
    }
}
