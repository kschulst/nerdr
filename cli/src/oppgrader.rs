//! `nerdr oppgrader`: bytter til kjernen som kom med denne nerdr, i kjernen kommandoen
//! gjelder og i de andre med navn som kjører en annen versjon. Kjernen kjører den nye
//! binæren i samme prosess, og terminalene lever videre. En kjerne fra før `core.upgrade`
//! kan ikke det, og der startes Claude-ene på nytt med `--resume`, og resten stoppes.

use std::fs::File;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, thread};

use nerdr_core_protocol::terminal::StartParams;
use nerdr_client::agent::{Claude, ClaudeState};
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::cores::{self, ChooseError, ListedCore};
use nerdr_client::dirs;
use nerdr_client::id::ConversationId;
use nerdr_client::launch::{self, Launch};
use nerdr_client::link::{Core, IfDown, bundled_binary, connect_blocking};
use nerdr_core_protocol::methods::CoreUpgrade;
use nerdr_core_protocol::restore::UpgradeParams;
use nerdr_core_protocol::{CORE_VERSION, ErrorKind};
use nerdr_client::terminal::{Labels, Terminal};
use nerdr_client::text::with_tilde;
use serde_json::json;

use crate::kommandoer::{kjernefeil, norsk_tilkoblingsfeil, roster_fra, skriv};

/// Kjernen stopper hver terminal med en frist på 2 sekunder, alle samtidig.
const VENT_PÅ_STOPP: Duration = Duration::from_secs(15);

struct Flytt {
    samtale: ConversationId,
    mappe: PathBuf,
    navn: String,
    navngitt: bool,
    opptatt: bool,
}

/// Det som skal skje med én kjerne.
struct Plan {
    kjerne: Core,
    /// Navnet folk ser, eller id-en når kjernen ikke har fått et.
    navn: String,
    flytt: Vec<Flytt>,
    stoppes: Vec<String>,
}

/// `fra` er versjonen kjernen hadde da byttet ble bestilt. Er den byttet siden, gjelder
/// ikke bestillingen.
pub fn oppgrader(ja: bool, fra: Option<&str>) -> io::Result<()> {
    let i_kjernen = env::var_os("NERDR_CORE_TERMINAL").is_some();
    // Uten noe som sier hvilken, byttes alle, så det er ikke en feil at det finnes flere.
    let kjerne = match cores::choose(crate::kommandoer::ønsket_kjerne()) {
        Err(ChooseError::Several(kjerner)) => {
            let første = kjerner.iter().find(|k| k.running).unwrap_or(&kjerner[0]);
            Core::named(&første.id)?
        }
        valgt => valgt.map_err(crate::kommandoer::norsk_valgfeil)?,
    };
    let kjerner = nerdr_client::cores::list(false).unwrap_or_default();
    let andre = if crate::kommandoer::ønsket_kjerne().is_some() { Vec::new() } else { andre_kjerner(&kjerne, &kjerner) };
    let navn = kjerner.iter().find(|k| k.id == kjerne.id()).and_then(|k| k.name.clone()).unwrap_or_else(|| kjerne.id());
    // Det løsrevne byttet tar låsene selv.
    let mut _låser = Vec::new();
    if !i_kjernen {
        for k in std::iter::once(&kjerne).chain(andre.iter().map(|(k, _)| k)) {
            _låser.push(lås(&låsfil(k)?)?);
        }
    }
    let Some(kjører) = versjon(&kjerne)? else {
        return skriv("Ingen kjerne kjører, så det er ingenting å oppgradere.\n");
    };
    if let Some(fra) = fra
        && fra != kjører
    {
        return skriv(&format!("Kjernen er byttet siden, og er nå {kjører}. Ingenting er endret.\n"));
    }
    let binær = bundled_binary();
    let mut gamle = Vec::new();
    for (k, navn) in andre {
        if versjon(&k)?.is_some_and(|v| v != CORE_VERSION) && !bytt_på_stedet(&k, &navn, &binær)? {
            gamle.push((k, navn));
        }
    }
    let hoved_byttet = bytt_på_stedet(&kjerne, &navn, &binær)?;
    if hoved_byttet && gamle.is_empty() {
        return Ok(());
    }

    let claude_code = ClaudeCode::from_env();
    let mut planer = Vec::new();
    for (k, navn) in gamle {
        if let Some((plan, _)) = planlegg(&k, navn, &claude_code)? {
            planer.push(plan);
        }
    }
    let hoved = if hoved_byttet { None } else { planlegg(&kjerne, navn, &claude_code)?.map(|(plan, _)| plan) };
    let alle: Vec<&Plan> = planer.iter().chain(hoved.iter()).collect();
    if alle.is_empty() {
        return Ok(());
    }

    let mut ut = String::from("\nEn kjerne fra før nerdr kunne bytte kjernen uten å stoppe noe, må startes på nytt denne ene gangen.\n");
    ut += &format!("Den nye kjernen er {}.\n", binær.display());
    if let [plan] = alle.as_slice() {
        ut += &plan_ut(plan, "");
    } else {
        for plan in &alle {
            ut += &format!("\nKjernen {}:\n", plan.navn);
            ut += &plan_ut(plan, "  ");
        }
    }
    skriv(&ut)?;

    if !ja && !spør_om_lov()? {
        return skriv("Avbrutt. Ingenting er endret.\n");
    }
    // Kommandoen kjører i en terminal i kjernen den skal stoppe, og ville dø med den.
    if i_kjernen {
        // Den som er byttet alt, har den nye versjonen, og byttet i bakgrunnen gjelder fortsatt.
        return fortsett_løsrevet(if hoved_byttet { Some(CORE_VERSION) } else { fra });
    }
    // Den kommandoen gjelder til slutt, som den eneste før det fantes flere.
    for plan in alle {
        bytt(&plan.kjerne, &binær, &plan.flytt)?;
    }
    Ok(())
}

/// `None` når kjernen ikke kjører.
fn versjon(kjerne: &Core) -> io::Result<Option<String>> {
    let tilkoblet = connect_blocking(kjerne, IfDown::Leave).map_err(norsk_tilkoblingsfeil)?;
    Ok(tilkoblet.map(|(_, ulik)| ulik.map_or_else(|| CORE_VERSION.to_string(), |u| u.core)))
}

/// Usant når kjernen er fra før `core.upgrade` og må startes på nytt.
fn bytt_på_stedet(kjerne: &Core, navn: &str, binær: &Path) -> io::Result<bool> {
    let Some((mut c, _)) = connect_blocking(kjerne, IfDown::Leave).map_err(norsk_tilkoblingsfeil)? else {
        return Ok(true);
    };
    let params = UpgradeParams { binary: binær.to_string_lossy().into_owned() };
    match c.call::<CoreUpgrade>(&params) {
        // Kjernen lukker tilkoblingen når den kjører den nye binæren.
        Err(nerdr_core_protocol::Error::Closed | nerdr_core_protocol::Error::Io(_)) => {}
        Err(nerdr_core_protocol::Error::Rpc(e)) if e.data.kind == ErrorKind::MethodNotFound => return Ok(false),
        Err(feil) => return Err(kjernefeil(feil)),
        Ok(_) => return Err(io::Error::other("kjernen svarte uten å bytte")),
    }
    let frist = Instant::now() + Duration::from_secs(5);
    loop {
        match connect_blocking(kjerne, IfDown::Leave) {
            Ok(Some((_, None))) => {
                skriv(&format!("Kjernen {navn} er byttet til {CORE_VERSION}. Terminalene kjører videre.\n"))?;
                return Ok(true);
            }
            Ok(Some((_, Some(ulik)))) => {
                return Err(io::Error::other(format!("kjernen {navn} er fortsatt {}, ikke {}", ulik.core, ulik.bundled)));
            }
            Ok(None) | Err(_) if Instant::now() < frist => thread::sleep(Duration::from_millis(50)),
            Ok(None) => return Err(io::Error::other(format!("kjernen {navn} svarer ikke etter byttet"))),
            Err(e) => return Err(norsk_tilkoblingsfeil(e)),
        }
    }
}

/// De andre kjernene med navn som kjører. En kjerne uten navn er startet for en test, og
/// Claude-ene i den skal ikke startes på nytt av et bytte de ikke ba om.
fn andre_kjerner(kjerne: &Core, kjerner: &[ListedCore]) -> Vec<(Core, String)> {
    andre(&kjerne.id(), kjerner).into_iter().filter_map(|(id, navn)| Some((Core::named(&id).ok()?, navn))).collect()
}

fn andre(id: &str, kjerner: &[ListedCore]) -> Vec<(String, String)> {
    kjerner
        .iter()
        .filter(|k| k.running && k.id != id)
        .filter_map(|k| Some((k.id.clone(), k.name.clone()?)))
        .collect()
}

/// `None` når kjernen ikke kjører. Ellers planen og versjonen den kjører.
fn planlegg(kjerne: &Core, navn: String, claude_code: &ClaudeCode) -> io::Result<Option<(Plan, String)>> {
    let Some((mut c, ulik)) = connect_blocking(kjerne, IfDown::Leave).map_err(norsk_tilkoblingsfeil)? else {
        return Ok(None);
    };
    let kjører = ulik.map_or_else(|| CORE_VERSION.to_string(), |u| u.core);
    let roster = roster_fra(&mut c, claude_code)?;
    drop(c);
    let levende: Vec<&Terminal> = roster.terminals().iter().filter(|t| t.exit().is_none()).collect();
    let claude_er: Vec<&Terminal> = levende.iter().copied().filter(|t| t.claude).collect();
    let (mut flytt, mut stoppes) = (Vec::new(), Vec::new());
    for t in &claude_er {
        let registrert = roster.registered(&t.id);
        let Some(samtale) = registrert.map(|r| r.conversation.clone()) else {
            stoppes.push(format!("{}  {}", t.id, with_tilde(&t.folder)));
            continue;
        };
        let mappe = claude_code.find(&samtale).map_or_else(|| t.folder.clone(), |s| s.folder);
        // En kjerne uten sesjonsnavn gir id-en som navn.
        let uten_navn = [String::new(), t.session.to_string(), t.id.to_string()].contains(&t.session_name);
        let navn = if uten_navn { launch::claude(&mappe, Launch::default()).session_name.unwrap_or_default() } else { t.session_name.clone() };
        let tilstand = Claude::of(t, registrert).state;
        // Det som kjører i bakgrunnen, stoppes også når Claude-en startes på nytt.
        let opptatt = matches!(tilstand, Some(ClaudeState::Working | ClaudeState::Asking)) || t.status().is_some_and(nerdr_client::agent::in_background);
        flytt.push(Flytt { samtale, mappe, navn, navngitt: t.labels.named, opptatt });
    }
    stoppes.extend(levende.iter().filter(|t| !t.claude).map(|t| format!("{}  {}  {}", t.id, t.tab_name(), with_tilde(&t.folder))));
    Ok(Some((Plan { kjerne: kjerne.clone(), navn, flytt, stoppes }, kjører)))
}

fn plan_ut(plan: &Plan, innrykk: &str) -> String {
    let mut ut = String::new();
    if !plan.flytt.is_empty() {
        ut += &format!("\n{innrykk}Startes på nytt med samtalen sin:\n");
        for f in &plan.flytt {
            let opptatt = if f.opptatt { "  (holder på nå, og avbrytes)" } else { "" };
            ut += &format!("{innrykk}  {}  {}{opptatt}\n", f.navn, with_tilde(&f.mappe));
        }
    }
    if !plan.stoppes.is_empty() {
        ut += &format!("\n{innrykk}Stoppes og kommer ikke tilbake:\n");
        for linje in &plan.stoppes {
            ut += &format!("{innrykk}  {linje}\n");
        }
    }
    ut
}

fn spør_om_lov() -> io::Result<bool> {
    if !io::stdin().is_terminal() {
        return Err(io::Error::other("kjør med --ja for å oppgradere uten å bli spurt"));
    }
    skriv("\nFortsette? [j/N] ")?;
    // stdout tømmes ved linjeskift, og spørsmålet har ikke noe.
    io::stdout().flush()?;
    let mut svar = String::new();
    io::stdin().lock().read_line(&mut svar)?;
    Ok(matches!(svar.trim(), "j" | "J" | "ja" | "y"))
}

/// Et nytt bytte mens det forrige starter Claude-ene, finner dem uten registrert samtale,
/// og da kommer de ikke tilbake.
fn lås(sti: &Path) -> io::Result<File> {
    use std::os::fd::AsRawFd;
    let fil = File::options().create(true).truncate(false).write(true).open(sti)?;
    // SAFETY: fila lever gjennom kallet, og låsen slippes når den lukkes.
    if unsafe { libc::flock(fil.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let feil = io::Error::last_os_error();
        if feil.kind() == io::ErrorKind::WouldBlock {
            return Err(io::Error::other("et annet kjernebytte pågår. Vent til det er ferdig, og prøv igjen"));
        }
        return Err(feil);
    }
    Ok(fil)
}

/// Én per kjerne, så et bytte i en testkjerne ikke venter på `default`.
fn låsfil(kjerne: &Core) -> io::Result<PathBuf> {
    let sesjon = kjerne.id();
    let mappe = dirs::data_dir().ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    std::fs::create_dir_all(&mappe)?;
    Ok(mappe.join(format!("oppgrader-{sesjon}.lock")))
}

fn fortsett_løsrevet(fra: Option<&str>) -> io::Result<()> {
    let mappe = dirs::data_dir().ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    std::fs::create_dir_all(&mappe)?;
    let logg = mappe.join("oppgrader.log");
    let fil = File::create(&logg)?;
    let mut kommando = Command::new(env::current_exe()?);
    kommando.args(["oppgrader", "--ja"]);
    if let Some(fra) = fra {
        kommando.args(["--fra", fra]);
    }
    if let Some(kjerne) = crate::kommandoer::ønsket_kjerne() {
        kommando.args(["--kjerne", kjerne]);
    }
    kommando
        .env_remove("NERDR_CORE_TERMINAL")
        .stdin(Stdio::null())
        .stdout(fil.try_clone()?)
        .stderr(fil)
        // Kjernen stopper prosessgruppen til terminalen, ikke denne.
        .process_group(0)
        .spawn()?;
    skriv(&format!(
        "\nTerminalen du står i, stoppes også. Oppgraderingen fortsetter i bakgrunnen, og loggen er i {}.\n",
        with_tilde(&logg)
    ))
}

fn bytt(kjerne: &Core, binær: &Path, flytt: &[Flytt]) -> io::Result<()> {
    let pid = kjerne.pid()?;
    // SAFETY: et signal til en prosess, uten minne som deles.
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        return Err(io::Error::other(format!("fikk ikke stoppet kjernen ({pid}): {}", io::Error::last_os_error())));
    }
    let frist = Instant::now() + VENT_PÅ_STOPP;
    // SAFETY: signal 0 sjekker bare om prosessen finnes.
    while unsafe { libc::kill(pid, 0) } == 0 {
        if Instant::now() > frist {
            return Err(io::Error::other(format!("kjernen ({pid}) stoppet ikke innen {} sekunder", VENT_PÅ_STOPP.as_secs())));
        }
        thread::sleep(Duration::from_millis(100));
    }
    skriv("Den gamle kjernen er stoppet.\n")?;

    let mut c = connect_blocking(&kjerne.clone().with_binary(binær), IfDown::Start).map_err(norsk_tilkoblingsfeil)?.map(|(c, _)| c).ok_or_else(|| io::Error::other("den nye kjernen startet ikke"))?;
    // Claude-ene startes her, så appen skal ikke åpne dem igjen fra lista den gamle kjernen lot etter seg.
    // Går det ikke, er det ingen grunn til å la være å starte dem.
    let _ = nerdr_client::restore::take(&mut c);
    let mut feil = 0;
    for f in flytt {
        // Uten `-n`, som ville gitt samtalen sesjonsnavnet som tittel.
        let valg = Launch { conversation: Some(&f.samtale), ..Launch::default() };
        let params = StartParams {
            session_name: Some(f.navn.clone()),
            labels: Labels::for_claude_start(None, f.navngitt),
            ..launch::with_links_from_settings(launch::claude(&f.mappe, valg))
        };
        match c.request("terminal.start", json!(params)) {
            Ok(_) => skriv(&format!("Startet {} på nytt.\n", f.navn))?,
            Err(e) => {
                feil += 1;
                skriv(&format!("Fikk ikke startet {}: {}\n", f.navn, kjernefeil(e)))?;
            }
        }
    }
    if feil > 0 {
        return Err(io::Error::other(format!("{feil} av {} Claude-er startet ikke", flytt.len())));
    }
    skriv("Ferdig.\n")
}

#[cfg(test)]
mod tester {
    use super::*;

    fn kjerne(id: &str, navn: Option<&str>, kjører: bool) -> ListedCore {
        ListedCore { id: id.into(), name: navn.map(String::from), running: kjører, version: None, terminals: None }
    }

    #[test]
    fn de_andre_er_kjernene_med_navn_som_kjører() {
        let kjerner = [
            kjerne("default", Some("main"), true),
            kjerne("k7f3", Some("fagdag"), true),
            kjerne("k9a1", Some("jobb"), false),
            kjerne("probe1", None, true),
        ];
        assert_eq!(andre("default", &kjerner), [("k7f3".to_string(), "fagdag".to_string())]);
        assert_eq!(andre("k7f3", &kjerner), [("default".to_string(), "main".to_string())]);
    }

    #[test]
    fn planen_har_samtalene_som_startes_og_det_som_stoppes() {
        let plan = Plan {
            kjerne: Core::at(Path::new("/tmp/x/fagdag.sock")),
            navn: "fagdag".into(),
            flytt: vec![Flytt { samtale: ConversationId::parse("abc").unwrap(), mappe: "/tmp/p".into(), navn: "api".into(), navngitt: false, opptatt: true }],
            stoppes: vec!["t4  zsh  /tmp/p".into()],
        };
        assert_eq!(
            plan_ut(&plan, "  "),
            "\n  Startes på nytt med samtalen sin:\n    api  /tmp/p  (holder på nå, og avbrytes)\n\n  Stoppes og kommer ikke tilbake:\n    t4  zsh  /tmp/p\n"
        );
    }

    #[test]
    fn bare_ett_bytte_om_gangen() {
        let sti = env::temp_dir().join(format!("nerdr-lås-{}", std::process::id()));
        let første = lås(&sti).unwrap();
        assert!(lås(&sti).unwrap_err().to_string().contains("et annet kjernebytte pågår"));
        drop(første);
        assert!(lås(&sti).is_ok());
        std::fs::remove_file(sti).unwrap();
    }

}
