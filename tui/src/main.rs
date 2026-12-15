mod app;
mod appen;
mod bokser;
mod diff;
mod forklar;
mod grupper;
mod handlinger;
mod hjelp;
mod historikk;
mod kommandoer;
mod kopimodus;
mod markering;
mod omverden;
mod oppgrader;
mod palett;
mod popup;
mod taster;
#[cfg(test)]
mod tester;
mod tegn;
mod innstillinger;
mod utseende;

use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::Arc;
use std::{env, io, thread};

use app::App;
use historikk::Historikk;
use kopimodus::Kopimodus;
use nerdr_kjerne::kobling::{self, Melding};
use nerdr_kjerne::{konfigkatalog, nå_ms, start};
use markering::Markering;
use nerdr_core_protocol::screen::Screen;
use omverden::Kjerne;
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
    Velger(Arc<AtomicBool>, nerdr_kjerne::ny::Funn),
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
    Limt { id: String, tekst: String },
    /// Radene over skjermen til terminalen `id`.
    Historikk { id: String },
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
    Stopp(Vec<String>),
    /// Teksten kjernen ikke ville ha før den var godkjent, til terminalen.
    LimInn { id: String, tekst: String },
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
    let mut args: Vec<String> = env::args().skip(1).collect();
    let prompt = args.iter().position(|a| a == "--").map(|i| args.split_off(i)[1..].join(" "));
    let (Some(fortsett), Some(navn)) = (ta_verdi(&mut args, "--fortsett"), ta_verdi(&mut args, "--navn")) else {
        bruk();
    };
    let json = ta_flagg(&mut args, "--json");
    let chat = ta_flagg(&mut args, "--chat");
    let ja = ta_flagg(&mut args, "--ja");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let valg = start::Valg {
        samtale: fortsett.as_deref(),
        navn: navn.as_deref().filter(|n| !n.is_empty()),
        prompt: prompt.as_deref().filter(|p| !p.is_empty()),
    };
    let flagg_for_ny = fortsett.is_some() || navn.is_some() || prompt.is_some() || chat;

    let res = match args.as_slice() {
        [] if !json && !flagg_for_ny => appen::åpne(),
        ["--tui"] if !json && !flagg_for_ny => kjør(),
        ["liste"] if !flagg_for_ny => kommandoer::liste(json),
        ["samtaler"] if !flagg_for_ny => kommandoer::samtaler(json),
        ["forklar"] if !json && !flagg_for_ny => kommandoer::skriv(&forklar::tekst()),
        ["oppgrader"] if !json && !flagg_for_ny => oppgrader::oppgrader(ja),
        ["diff"] if !json && !flagg_for_ny => diff::diff(None),
        ["diff", kilde] if !json && !flagg_for_ny => diff::diff(Some(kilde)),
        ["ny"] if chat && valg.samtale.is_none() => kommandoer::ny_chat(valg, json),
        ["ny"] if valg.samtale.is_some() && !chat => kommandoer::ny(None, valg, json),
        ["ny", mappe] if !chat => kommandoer::ny(Some(mappe), valg, json),
        ["-h" | "--help"] => {
            print!("{}", hjelp::tekst());
            Ok(())
        }
        ["-v" | "-V" | "--version"] => {
            println!("nerdr {}", hjelp::versjon());
            Ok(())
        }
        _ => bruk(),
    };
    if let Err(feil) = res {
        eprintln!("nerdr: {feil}");
        std::process::exit(1);
    }
}

fn bruk() -> ! {
    eprintln!(
        "bruk: nerdr [--tui | liste | samtaler | ny <mappe> | ny --chat | ny --fortsett <id> [mappe] | diff [mappe | pr-lenke] | forklar | oppgrader [--ja]] [--json], eller nerdr --help\n      \
         nerdr ny tar også --navn <navn> og -- <prompt>"
    );
    std::process::exit(2);
}

/// Fjerner `navn verdi` fra `args`. Ytterst `None` når verdien mangler.
fn ta_verdi(args: &mut Vec<String>, navn: &str) -> Option<Option<String>> {
    let Some(i) = args.iter().position(|a| a == navn) else { return Some(None) };
    if i + 1 >= args.len() {
        return None;
    }
    let verdi = args.remove(i + 1);
    args.remove(i);
    Some(Some(verdi))
}

fn ta_flagg(args: &mut Vec<String>, navn: &str) -> bool {
    let før = args.len();
    args.retain(|a| a != navn);
    args.len() < før
}

fn kjør() -> io::Result<()> {
    if env::var_os("NERDR_CORE_TERMINAL").is_some() {
        return Err(io::Error::other("du er allerede inne i nerdr."));
    }
    tegn::bruk_farger(palett::les());
    let (kobling, meldinger) = kobling::koble_til()?;
    let (tx, rx) = mpsc::channel();
    let kjerne_tx = tx.clone();
    thread::spawn(move || {
        while let Ok(melding) = meldinger.recv() {
            if kjerne_tx.send(Hendelse::Kjerne(melding)).is_err() {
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
    let mut app = App::ny(Box::new(Kjerne::ny(kobling, konfigkatalog())), prosjekter_tx);
    if let Some(tekst) = kobling::annen_versjon() {
        app.beskjed(tekst.into());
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

