//! `liste`, `samtaler` og `ny`: det samme som i TUI-et, for script og agenter.
//!
//! JSON-formatet har `versjon`. Felt legges til, men endres ikke, så det som
//! leser det, ikke slutter å virke.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use nerdr_core_protocol::Connection;
use nerdr_core_protocol::session::SessionListResult;
use nerdr_core_protocol::terminal::{ListResult, Terminal as KjerneTerminal};
use nerdr_kjerne::kobling::forbindelse;
use nerdr_kjerne::agent;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::register::{self, Claude, Tilstand};
use nerdr_kjerne::samtaler::Samtale;
use nerdr_kjerne::terminaler::{self, Terminal};
use nerdr_kjerne::{git, konfigkatalog, ms, nå_ms, samtaler, start};
use serde_json::{Value, json};

use nerdr_kjerne::grupper::{self, Plassering, Rad, glyf};
use nerdr_kjerne::ny;
use nerdr_kjerne::tekst::{mappenavn, varighet};

const VERSJON: u32 = 1;

/// En Claude i kjernen, med det `liste` viser om den.
pub(crate) struct Oppføring<'a> {
    pub(crate) terminal: &'a Terminal,
    pub(crate) claude: Claude,
    merke: Merke,
    /// Da Claude-en kom inn i delen, som i TUI-et.
    siden: Option<u64>,
    /// Fanen i sesjonen, talt fra 0 etter når terminalene ble laget.
    vindu: usize,
}

/// Gruppert og sortert som lista i TUI-et. Uten kjerne er det ingen Claude-er,
/// og `liste` starter ingen.
pub fn liste(som_json: bool) -> io::Result<()> {
    let terminaler = terminaler_uten_start()?.unwrap_or_default();
    skriv(&liste_ut(&terminaler, &registeret(), som_json))
}

/// Det `liste` skriver, uten kjernen, så fasiten kan lages fra en fast liste.
pub(crate) fn liste_ut(terminaler: &[Terminal], registeret: &Path, som_json: bool) -> String {
    let oppføringer = oppføringer(terminaler, registeret);
    let kort: Vec<Terminal> = oppføringer.iter().map(|o| o.terminal.clone()).collect();
    let rader = rader(&kort, &oppføringer);
    let i_rekkefølge: Vec<&Oppføring> = rader.iter().filter_map(|r| oppføring(&oppføringer, r)).collect();

    if som_json {
        return format!("{}\n", liste_json(&i_rekkefølge));
    }
    let mut ut = String::new();
    if oppføringer.is_empty() {
        ut += "Ingen Claude-er.\n";
    }
    for rad in &rader {
        let Some(o) = oppføring(&oppføringer, rad) else {
            match rad {
                Rad::Tom => ut.push('\n'),
                Rad::Overskrift(o) => {
                    let _ = writeln!(ut, "{}", o.tittel());
                }
                _ => {}
            }
            continue;
        };
        let mappe = &o.terminal.mappe;
        let repo = git::les(mappe);
        let navn = repo.as_ref().map_or_else(|| mappenavn(mappe), |r| r.navn.clone());
        let branch = repo.and_then(|r| r.branch).map(|b| format!(" › {b}")).unwrap_or_default();
        let oppgave = o.terminal.oppgave().map(|t| format!("  {t}")).unwrap_or_default();
        let sesjon = &o.terminal.sesjonsnavn;
        let _ = writeln!(ut, "{}  {:<5}  {sesjon}  {navn}{branch}{oppgave}", glyf(o.merke), o.terminal.id);
    }
    ut
}

pub fn samtaler(som_json: bool) -> io::Result<()> {
    let terminaler = terminaler_uten_start()?.unwrap_or_default();
    skriv(&samtaler_ut(&terminaler, &konfigkatalog(), som_json))
}

/// `konfig` er mappa til Claude Code, med `sessions` og `projects`.
pub(crate) fn samtaler_ut(terminaler: &[Terminal], konfig: &Path, som_json: bool) -> String {
    let kjører = kjørende_samtaler(terminaler, &konfig.join("sessions"));
    let samtaler = samtaler::siste(&konfig.join("projects"), ny::SAMTALER, &kjører);

    if som_json {
        return format!("{}\n", samtaler_json(&samtaler));
    }
    let mut ut = String::new();
    if samtaler.is_empty() {
        ut += "Ingen tidligere samtaler.\n";
    }
    for s in &samtaler {
        let alder = varighet(nå_ms().saturating_sub(ms(s.endret)));
        let _ = writeln!(ut, "{alder:>4}  {}  {}  {}", s.id, mappenavn(&s.mappe), s.tittel);
    }
    ut
}

/// Uten `mappe` fortsettes samtalen i mappa den hørte til.
pub fn ny(mappe: Option<&str>, valg: start::Valg, som_json: bool) -> io::Result<()> {
    let fortsett = valg.samtale;
    if let Some(id) = fortsett.filter(|id| !samtaler::gyldig_id(id)) {
        return Err(io::Error::other(format!("{id} er ikke en id for en samtale")));
    }
    // Uten start, så en feil i argumentene ikke starter en kjerne.
    let mut forbindelse = forbindelse(false)?;
    let eksisterende = match forbindelse.as_mut() {
        Some(c) => terminaler_fra(c)?,
        None => Vec::new(),
    };
    if let Some(id) = fortsett
        && let Some(t) = terminal_med_samtale(&eksisterende, &registeret(), id)
    {
        return Err(io::Error::other(format!("samtalen {id} kjører alt, i {}", t.id)));
    }
    let mappe: PathBuf = match (mappe, fortsett) {
        (Some(mappe), _) => {
            fs::canonicalize(mappe).map_err(|feil| io::Error::other(format!("fant ikke mappa {mappe}: {feil}")))?
        }
        (None, Some(id)) => samtaler::finn(&konfigkatalog().join("projects"), id)
            .ok_or_else(|| io::Error::other(format!("fant ingen samtale med id {id}")))?
            .mappe,
        (None, None) => unreachable!("main krever mappe eller --fortsett"),
    };
    if !mappe.is_dir() {
        return Err(io::Error::other(format!("{} er ikke en mappe", mappe.display())));
    }

    let mut c = match forbindelse {
        Some(c) => c,
        None => forbindelse_med_start()?,
    };
    let mut params = start::claude(&mappe, valg);
    if let Some(forelder) = std::env::var("NERDR_CORE_TERMINAL").ok().filter(|t| !t.is_empty()) {
        params.labels.insert(terminaler::FORELDER.into(), forelder);
    }
    let svar = c.request("terminal.start", json!(params)).map_err(kjernefeil)?;
    let startet: KjerneTerminal = serde_json::from_value(svar).map_err(io::Error::other)?;
    // Kjernen kan ha lagt et tall på navnet, og svaret har bare id-en.
    let svar = c.request("session.list", json!({})).map_err(kjernefeil)?;
    let sesjoner: SessionListResult = serde_json::from_value(svar).map_err(io::Error::other)?;
    let t = terminaler::fra_kjernen(&startet, &sesjoner.sessions);

    skriv(&if som_json {
        format!("{}\n", ny_json(&t, &mappe, valg.navn))
    } else {
        format!("Startet Claude i {} ({}, sesjonen {}).\n", mappe.display(), t.id, t.sesjonsnavn)
    })
}

pub fn ny_chat(valg: start::Valg, som_json: bool) -> io::Result<()> {
    let mappe = start::chatmappe().map_err(|feil| io::Error::other(format!("fikk ikke laget mappa for chat: {feil}")))?;
    ny(Some(&mappe.to_string_lossy()), valg, som_json)
}

/// `println!` får panikk når den som leser, lukker, som `nerdr samtaler | head`.
pub fn skriv(tekst: &str) -> io::Result<()> {
    match io::stdout().lock().write_all(tekst.as_bytes()) {
        Err(feil) if feil.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        res => res,
    }
}

pub(crate) fn registeret() -> PathBuf {
    konfigkatalog().join("sessions")
}

pub(crate) fn kjernefeil(feil: nerdr_core_protocol::Error) -> io::Error {
    io::Error::other(format!("kjernen svarte med feil: {feil}"))
}

fn forbindelse_med_start() -> io::Result<Connection> {
    forbindelse(true)?.ok_or_else(|| io::Error::other("fikk ikke kontakt med kjernen"))
}

/// `None` når ingen kjerne lytter.
fn terminaler_uten_start() -> io::Result<Option<Vec<Terminal>>> {
    forbindelse(false)?.map(|mut c| terminaler_fra(&mut c)).transpose()
}

pub(crate) fn terminaler_fra(c: &mut Connection) -> io::Result<Vec<Terminal>> {
    let svar = c.request("terminal.list", json!({})).map_err(kjernefeil)?;
    let liste: ListResult = serde_json::from_value(svar).map_err(io::Error::other)?;
    Ok(liste.terminals.iter().map(|t| terminaler::fra_kjernen(t, &liste.sessions)).collect())
}

/// Claude-ene som kjører, uten dem som har avsluttet.
pub(crate) fn oppføringer<'a>(alle: &'a [Terminal], registeret: &Path) -> Vec<Oppføring<'a>> {
    alle.iter()
        .filter(|t| t.claude && t.avsluttet.is_none())
        .filter_map(|t| {
            let samtale = register::samtale(registeret, t.pid);
            let agent = agent::agent(t, samtale.as_ref(), false)?;
            // En Claude ingen nerdr har vært inne i, regnes som sett, som i TUI-et.
            let merke = agent.merke(t.sett.unwrap_or(u64::MAX));
            Some(Oppføring { terminal: t, claude: t.claude(samtale.as_ref()), merke, siden: agent.endret(), vindu: fane(alle, t) })
        })
        .collect()
}

/// Id-ene gjenbrukes aldri, så rekkefølgen på dem er rekkefølgen terminalene ble laget i.
fn fane(alle: &[Terminal], t: &Terminal) -> usize {
    alle.iter().filter(|a| a.sesjon == t.sesjon && terminaler::nummer(&a.id) < terminaler::nummer(&t.id)).count()
}

/// Radene i lista, som i TUI-et. `kort` er terminalene til `oppføringer`.
fn rader<'a>(kort: &'a [Terminal], oppføringer: &[Oppføring]) -> Vec<Rad<'a>> {
    grupper::rader(kort, |t| {
        let o = oppføringer.iter().find(|o| o.terminal.id == t.id)?;
        Some(Plassering::fra(o.merke, o.siden))
    })
}

fn oppføring<'a>(oppføringer: &'a [Oppføring], rad: &Rad) -> Option<&'a Oppføring<'a>> {
    match rad {
        Rad::Kort(t, _) => oppføringer.iter().find(|o| o.terminal.id == t.id),
        _ => None,
    }
}

/// Samtalene som kjører i terminalene i kjernen, fra registeret på pid-en.
fn kjørende_samtaler(terminaler: &[Terminal], registeret: &Path) -> HashSet<String> {
    terminaler
        .iter()
        .filter(|t| t.avsluttet.is_none())
        .filter_map(|t| register::samtale(registeret, t.pid))
        .map(|s| s.id)
        .collect()
}

fn terminal_med_samtale<'a>(terminaler: &'a [Terminal], registeret: &Path, id: &str) -> Option<&'a Terminal> {
    terminaler
        .iter()
        .filter(|t| t.avsluttet.is_none())
        .find(|t| register::samtale(registeret, t.pid).is_some_and(|s| s.id == id))
}

/// Det `liste --json` skriver. Feltnavnene er kontrakten med script og agenter,
/// så de endres ikke, og tester låser dem. `pane` er terminal-id-en, som `terminal`,
/// og `sesjon` er navnet på sesjonen.
fn liste_json(oppføringer: &[&Oppføring]) -> Value {
    let sesjoner: Vec<_> = oppføringer
        .iter()
        .map(|o| {
            let (t, c) = (o.terminal, &o.claude);
            let repo = git::les(&t.mappe);
            json!({
                "pane": t.id,
                "terminal": t.id,
                "sesjon": t.sesjonsnavn,
                "sesjon_id": t.sesjon,
                "vindu": o.vindu.to_string(),
                "tilstand": c.tilstand.map(tilstand),
                "merke": o.merke.navn(),
                "gruppe": o.merke.gruppe().navn(),
                "endret": c.endret,
                "mappe": t.mappe,
                "repo": repo.as_ref().map(|r| &r.navn),
                "branch": repo.and_then(|r| r.branch),
                "oppgave": t.oppgave(),
                "samtale": c.samtale,
                "sett": t.sett,
                "forelder": t.forelder,
            })
        })
        .collect();
    json!({ "versjon": VERSJON, "sesjoner": sesjoner })
}

fn samtaler_json(samtaler: &[Samtale]) -> Value {
    let samtaler: Vec<_> = samtaler
        .iter()
        .map(|s| json!({ "id": s.id, "mappe": s.mappe, "tittel": s.tittel, "endret": ms(s.endret) }))
        .collect();
    json!({ "versjon": VERSJON, "samtaler": samtaler })
}

fn ny_json(t: &Terminal, mappe: &Path, navn: Option<&str>) -> Value {
    json!({
        "versjon": VERSJON,
        "sesjon": t.sesjonsnavn,
        "sesjon_id": t.sesjon,
        "pane": t.id,
        "terminal": t.id,
        "mappe": mappe,
        "navn": navn,
    })
}

/// Verdiene står i JSON og endres ikke, så `Spør` er fortsatt «venter» her.
fn tilstand(t: Tilstand) -> &'static str {
    match t {
        Tilstand::Spør => "venter",
        Tilstand::Jobber => "jobber",
        Tilstand::Klar => "klar",
        Tilstand::Feil => "feil",
    }
}

#[cfg(test)]
mod tester {
    use std::time::{Duration, UNIX_EPOCH};

    use nerdr_core_protocol::terminal::{State, Status};

    use super::*;

    const UKJENT_REGISTER: &str = "/nonexistent/register";

    fn terminal(id: &str, sesjon: &str) -> Terminal {
        Terminal {
            id: id.into(),
            sesjon: format!("id-{sesjon}"),
            sesjonsnavn: sesjon.into(),
            tittel: "✳ Fiks testene".into(),
            forgrunn: String::new(),
            // Mappa er ikke i et git-repo, så `repo` blir `null`.
            mappe: PathBuf::from("/nonexistent/nerdr"),
            bredde: 80,
            høyde: 24,
            sett: Some(1_700_000_000_000),
            fra_nerdr: true,
            claude: true,
            forelder: None,
            avsluttet: None,
            status: None,
            startet: nå_ms(),
            pid: 0,
            diff: None,
        }
    }

    fn claude(tilstand: Tilstand, endret: u64) -> Claude {
        Claude {
            tilstand: Some(tilstand),
            endret,
            samtale: Some("00000000-0000-0000-0000-000000000000".to_string()),
        }
    }

    fn ny_oppføring<'a>(t: &'a Terminal, tilstand: Tilstand, endret: u64, sett: u64) -> Oppføring<'a> {
        let claude = claude(tilstand, endret);
        Oppføring { terminal: t, merke: Merke::fra(&claude, sett), siden: Some(endret), claude, vindu: 0 }
    }

    fn ider(kort: &[Terminal], oppføringer: &[Oppføring]) -> Vec<String> {
        rader(kort, oppføringer).iter().filter_map(|r| oppføring(oppføringer, r)).map(|o| o.terminal.id.clone()).collect()
    }

    fn nøkler(v: &Value) -> Vec<&str> {
        let mut nøkler: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        nøkler.sort();
        nøkler
    }

    #[test]
    fn liste_json_har_kontraktens_felt() {
        let t = terminal("t1", "nerdr");
        let o = Oppføring { vindu: 2, ..ny_oppføring(&t, Tilstand::Spør, 1_700_000_000_000, 1_700_000_000_000) };

        let v = liste_json(&[&o]);

        assert_eq!(nøkler(&v), ["sesjoner", "versjon"]);
        assert_eq!(v["versjon"], 1);
        let s = &v["sesjoner"][0];
        assert_eq!(
            nøkler(s),
            [
                "branch", "endret", "forelder", "gruppe", "mappe", "merke", "oppgave", "pane", "repo", "samtale", "sesjon", "sesjon_id",
                "sett", "terminal", "tilstand", "vindu",
            ]
        );
        assert_eq!(s["pane"], "t1");
        assert_eq!(s["terminal"], "t1");
        assert_eq!(s["sesjon"], "nerdr");
        assert_eq!(s["sesjon_id"], "id-nerdr");
        assert_eq!(s["vindu"], "2");
        assert_eq!(s["tilstand"], "venter");
        assert_eq!(s["merke"], "spør");
        assert_eq!(s["gruppe"], "venter");
        assert_eq!(s["oppgave"], "Fiks testene");
        assert_eq!(s["endret"], 1_700_000_000_000u64);
        assert_eq!(s["sett"], 1_700_000_000_000u64);
        assert!(s["repo"].is_null());
        assert!(s["branch"].is_null());
        assert!(s["forelder"].is_null());
    }

    #[test]
    fn bare_levende_claude_er_med() {
        let claude_t = terminal("t1", "a");
        let skall = Terminal { claude: false, ..terminal("t2", "a") };
        let ferdig = Terminal {
            avsluttet: Some(nerdr_core_protocol::terminal::Exit { code: Some(0), signal: None }),
            ..terminal("t3", "b")
        };
        let alle = [claude_t, skall, ferdig];

        let ider: Vec<&str> = oppføringer(&alle, Path::new(UKJENT_REGISTER)).iter().map(|o| o.terminal.id.as_str()).collect();

        assert_eq!(ider, ["t1"]);
    }

    #[test]
    fn en_claude_ingen_nerdr_har_vært_inne_i_regnes_som_sett() {
        let t = terminal("t1", "a");
        let utenfra = Terminal { fra_nerdr: false, ..t };

        assert_eq!(oppføringer(&[utenfra], Path::new(UKJENT_REGISTER))[0].merke, Merke::Sett);
    }

    #[test]
    fn vinduet_er_fanen_i_sesjonen_etter_id() {
        let alle = [terminal("t10", "a"), terminal("t2", "b"), terminal("t3", "a"), terminal("t9", "a")];

        let faner: Vec<usize> = alle.iter().map(|t| fane(&alle, t)).collect();

        assert_eq!(faner, [2, 0, 0, 1]);
    }

    #[test]
    fn aktive_før_ledige_og_nyest_først() {
        let kort = ["t1", "t2", "t3", "t4"].map(|id| terminal(id, id));
        let [a, b, c, d] = &kort;
        // Ledig: ferdig og sett. Aktiv: spør, og ferdig som ikke er sett.
        let oppføringer = [
            ny_oppføring(a, Tilstand::Klar, 10, u64::MAX),
            ny_oppføring(b, Tilstand::Spør, 20, 0),
            ny_oppføring(c, Tilstand::Klar, 30, 0),
            ny_oppføring(d, Tilstand::Klar, 40, u64::MAX),
        ];

        assert_eq!(ider(&kort, &oppføringer), ["t3", "t2", "t4", "t1"]);
    }

    #[test]
    fn en_som_starter_står_øverst_blant_de_aktive() {
        let starter = terminal("t1", "a");
        let spør = Terminal {
            status: Some(Status { state: State::Blocked, kind: None, message: None, title: None, app: None, changed: 20 }),
            ..terminal("t2", "b")
        };
        let alle = [spør, starter];

        let oppføringer = oppføringer(&alle, Path::new(UKJENT_REGISTER));

        assert_eq!(oppføringer[1].merke, Merke::Starter);
        assert_eq!(ider(&alle, &oppføringer), ["t1", "t2"]);
    }

    #[test]
    fn samtale_i_registeret_på_pid_kjører() {
        let katalog = std::env::temp_dir().join(format!("nerdr-kommandoer-{}", std::process::id()));
        fs::create_dir_all(&katalog).unwrap();
        fs::write(katalog.join("5.json"), r#"{"sessionId":"abc","updatedAt":1}"#).unwrap();
        let t = Terminal { pid: 5, ..terminal("t1", "a") };
        let ferdig = Terminal {
            pid: 5,
            avsluttet: Some(nerdr_core_protocol::terminal::Exit { code: Some(0), signal: None }),
            ..terminal("t2", "b")
        };

        assert_eq!(kjørende_samtaler(std::slice::from_ref(&t), &katalog), HashSet::from(["abc".to_string()]));
        assert_eq!(terminal_med_samtale(&[t], &katalog, "abc").map(|t| t.id.as_str()), Some("t1"));
        assert!(terminal_med_samtale(std::slice::from_ref(&ferdig), &katalog, "abc").is_none());
        assert!(kjørende_samtaler(&[ferdig], &katalog).is_empty());
        fs::remove_dir_all(katalog).unwrap();
    }

    #[test]
    fn samtaler_json_har_kontraktens_felt() {
        let s = Samtale {
            id: "00000000-0000-0000-0000-000000000000".to_string(),
            mappe: PathBuf::from("/nonexistent/nerdr"),
            tittel: "Fiks testene".to_string(),
            endret: UNIX_EPOCH + Duration::from_millis(1_700_000_000_000),
        };

        let v = samtaler_json(&[s]);

        assert_eq!(nøkler(&v), ["samtaler", "versjon"]);
        assert_eq!(v["versjon"], 1);
        let e = &v["samtaler"][0];
        assert_eq!(nøkler(e), ["endret", "id", "mappe", "tittel"]);
        assert_eq!(e["endret"], 1_700_000_000_000u64);
        assert_eq!(e["mappe"], "/nonexistent/nerdr");
        assert_eq!(e["tittel"], "Fiks testene");
    }

    #[test]
    fn ny_json_har_kontraktens_felt() {
        let v = ny_json(&terminal("t3", "nerdr"), Path::new("/nonexistent/nerdr"), Some("navn"));

        assert_eq!(nøkler(&v), ["mappe", "navn", "pane", "sesjon", "sesjon_id", "terminal", "versjon"]);
        assert_eq!(v["versjon"], 1);
        assert_eq!(v["sesjon"], "nerdr");
        assert_eq!(v["sesjon_id"], "id-nerdr");
        assert_eq!(v["pane"], "t3");
        assert_eq!(v["terminal"], "t3");
        assert_eq!(v["mappe"], "/nonexistent/nerdr");
        assert_eq!(v["navn"], "navn");
    }

    #[test]
    fn ny_json_navn_kan_være_null() {
        let v = ny_json(&terminal("t3", "nerdr"), Path::new("/nonexistent/nerdr"), None);

        assert!(v["navn"].is_null());
    }
}
