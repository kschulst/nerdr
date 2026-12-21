//! `nerdr oppgrader`: bytter til kjernen som kom med denne nerdr. Terminalene kan
//! ikke flyttes mellom kjerner, så Claude-ene startes på nytt med `--resume`, og
//! resten stoppes.

use std::fs::File;
use std::io::{self, BufRead, IsTerminal, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, thread};

use nerdr_core_protocol::paths;
use nerdr_core_protocol::terminal::StartParams;
use nerdr_client::agent::{Claude, ClaudeState};
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::dirs;
use nerdr_client::id::ConversationId;
use nerdr_client::launch::{self, Launch};
use nerdr_client::link::{IfDown, bundled_binary, connect_blocking, connect_blocking_with};
use nerdr_core_protocol::CORE_VERSION;
use nerdr_client::terminal::Terminal;
use nerdr_client::text::with_tilde;
use serde_json::json;

use crate::kommandoer::{kjernefeil, norsk_tilkoblingsfeil, roster_fra, skriv};

/// Kjernen stopper hver terminal med en frist på 2 sekunder, alle samtidig.
const VENT_PÅ_STOPP: Duration = Duration::from_secs(15);

struct Flytt {
    samtale: ConversationId,
    mappe: PathBuf,
    navn: String,
    opptatt: bool,
}

/// `fra` er versjonen kjernen hadde da byttet ble bestilt. Er den byttet siden, gjelder
/// ikke bestillingen.
pub fn oppgrader(ja: bool, fra: Option<&str>) -> io::Result<()> {
    let i_kjernen = env::var_os("NERDR_CORE_TERMINAL").is_some();
    // Det løsrevne byttet tar låsen selv.
    let _lås = if i_kjernen { None } else { Some(lås(&låsfil()?)?) };
    let Some((mut c, ulik)) = connect_blocking(IfDown::Leave).map_err(norsk_tilkoblingsfeil)? else {
        return skriv("Ingen kjerne kjører, så det er ingenting å oppgradere.\n");
    };
    let kjører = ulik.map_or_else(|| CORE_VERSION.to_string(), |u| u.core);
    if let Some(fra) = fra
        && fra != kjører
    {
        return skriv(&format!("Kjernen er byttet siden, og er nå {kjører}. Ingenting er endret.\n"));
    }
    let claude_code = ClaudeCode::from_env();
    let roster = roster_fra(&mut c, &claude_code)?;
    drop(c);
    let levende: Vec<&Terminal> = roster.terminals().iter().filter(|t| t.exit().is_none()).collect();
    let claude_er: Vec<&Terminal> = levende.iter().copied().filter(|t| t.claude).collect();
    let (mut flytt, mut uten_samtale) = (Vec::new(), Vec::new());
    for t in &claude_er {
        let registrert = roster.registered(&t.id);
        let Some(samtale) = registrert.map(|r| r.conversation.clone()) else {
            uten_samtale.push(format!("{}  {}", t.id, with_tilde(&t.folder)));
            continue;
        };
        let mappe = claude_code.find(&samtale).map_or_else(|| t.folder.clone(), |s| s.folder);
        // En kjerne uten sesjonsnavn gir id-en som navn.
        let uten_navn = [String::new(), t.session.to_string(), t.id.to_string()].contains(&t.session_name);
        let navn = if uten_navn { launch::claude(&mappe, Launch::default()).session_name.unwrap_or_default() } else { t.session_name.clone() };
        let tilstand = Claude::of(t, registrert).state;
        // Det som kjører i bakgrunnen, stoppes også når Claude-en startes på nytt.
        let opptatt = matches!(tilstand, Some(ClaudeState::Working | ClaudeState::Asking)) || t.status().is_some_and(nerdr_client::agent::in_background);
        flytt.push(Flytt { samtale, mappe, navn, opptatt });
    }
    let stoppes: Vec<String> = levende
        .iter()
        .filter(|t| !t.claude)
        .map(|t| format!("{}  {}  {}", t.id, t.tab_name(), with_tilde(&t.folder)))
        .collect();

    let binær = bundled_binary();
    let mut ut = format!("Den nye kjernen er {}.\n", binær.display());
    if !flytt.is_empty() {
        ut += "\nStartes på nytt med samtalen sin:\n";
        for f in &flytt {
            let opptatt = if f.opptatt { "  (holder på nå, og avbrytes)" } else { "" };
            ut += &format!("  {}  {}{opptatt}\n", f.navn, with_tilde(&f.mappe));
        }
    }
    if !uten_samtale.is_empty() || !stoppes.is_empty() {
        ut += "\nStoppes og kommer ikke tilbake:\n";
        for linje in uten_samtale.iter().chain(&stoppes) {
            ut += &format!("  {linje}\n");
        }
    }
    skriv(&ut)?;

    if !ja && !spør_om_lov()? {
        return skriv("Avbrutt. Ingenting er endret.\n");
    }
    // Kommandoen kjører i en terminal i kjernen den skal stoppe, og ville dø med den.
    if i_kjernen {
        return fortsett_løsrevet(fra);
    }
    bytt(&binær, &flytt)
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
fn låsfil() -> io::Result<PathBuf> {
    let socket = paths::socket_path().map_err(io::Error::other)?;
    let sesjon = socket.file_stem().unwrap_or_default().to_string_lossy().into_owned();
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

fn bytt(binær: &Path, flytt: &[Flytt]) -> io::Result<()> {
    let socket = paths::socket_path().map_err(io::Error::other)?;
    let pid = kjernens_pid(&socket)?;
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

    let mut c = connect_blocking_with(binær, IfDown::Start).map_err(norsk_tilkoblingsfeil)?.map(|(c, _)| c).ok_or_else(|| io::Error::other("den nye kjernen startet ikke"))?;
    // Claude-ene startes her, så appen skal ikke åpne dem igjen fra lista den gamle kjernen lot etter seg.
    // Går det ikke, er det ingen grunn til å la være å starte dem.
    let _ = nerdr_client::restore::take(&mut c);
    let mut feil = 0;
    for f in flytt {
        // Uten `-n`, som ville gitt samtalen sesjonsnavnet som tittel.
        let valg = Launch { conversation: Some(&f.samtale), ..Launch::default() };
        let params = StartParams { session_name: Some(f.navn.clone()), ..launch::with_links_from_settings(launch::claude(&f.mappe, valg)) };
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

/// Kjernen sier ikke selv hvilken prosess den er, men socketen gjør det.
#[cfg(target_os = "macos")]
fn kjernens_pid(socket: &Path) -> io::Result<i32> {
    use std::os::fd::AsRawFd;
    let strøm = UnixStream::connect(socket)?;
    let mut pid: libc::pid_t = 0;
    let mut lengde = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` og `lengde` lever gjennom kallet, og lengden er størrelsen på `pid`.
    let svar = unsafe {
        libc::getsockopt(strøm.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut lengde)
    };
    if svar != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(pid)
}

#[cfg(not(target_os = "macos"))]
fn kjernens_pid(socket: &Path) -> io::Result<i32> {
    use std::os::fd::AsRawFd;
    let strøm = UnixStream::connect(socket)?;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut lengde = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` og `lengde` lever gjennom kallet, og lengden er størrelsen på `cred`.
    let svar = unsafe {
        libc::getsockopt(strøm.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut lengde)
    };
    if svar != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(cred.pid)
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn bare_ett_bytte_om_gangen() {
        let sti = env::temp_dir().join(format!("nerdr-lås-{}", std::process::id()));
        let første = lås(&sti).unwrap();
        assert!(lås(&sti).unwrap_err().to_string().contains("et annet kjernebytte pågår"));
        drop(første);
        assert!(lås(&sti).is_ok());
        std::fs::remove_file(sti).unwrap();
    }

    #[test]
    fn pid_en_til_den_som_lytter_på_socketen() {
        let mappe = env::temp_dir().join(format!("nerdr-pid-{}", std::process::id()));
        std::fs::create_dir_all(&mappe).unwrap();
        let socket = mappe.join("s");
        let _lytter = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert_eq!(kjernens_pid(&socket).unwrap(), std::process::id() as i32);
        std::fs::remove_dir_all(mappe).unwrap();
    }
}
