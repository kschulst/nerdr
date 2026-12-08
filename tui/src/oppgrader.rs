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
use nerdr_kjerne::kobling::{forbindelse, forbindelse_med, medfølgende_binær};
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::tekst::med_tilde;
use nerdr_kjerne::{agent, konfigkatalog, samtaler, start};
use serde_json::json;

use crate::kommandoer::{kjernefeil, oppføringer, registeret, skriv, terminaler_fra};

/// Kjernen stopper hver terminal med en frist på 2 sekunder, alle samtidig.
const VENT_PÅ_STOPP: Duration = Duration::from_secs(15);

struct Flytt {
    samtale: String,
    mappe: PathBuf,
    navn: String,
    opptatt: bool,
}

pub fn oppgrader(ja: bool) -> io::Result<()> {
    let Some(mut c) = forbindelse(false)? else {
        return skriv("Ingen kjerne kjører, så det er ingenting å oppgradere.\n");
    };
    let terminaler = terminaler_fra(&mut c)?;
    drop(c);
    let prosjekter = konfigkatalog().join("projects");
    let claude_er = oppføringer(&terminaler, &registeret());
    let (mut flytt, mut uten_samtale) = (Vec::new(), Vec::new());
    for o in &claude_er {
        let t = o.terminal;
        let Some(samtale) = o.claude.samtale.clone() else {
            uten_samtale.push(format!("{}  {}", t.id, med_tilde(&t.mappe)));
            continue;
        };
        let mappe = samtaler::finn(&prosjekter, &samtale).map_or_else(|| t.mappe.clone(), |s| s.mappe);
        // En kjerne uten sesjonsnavn gir id-en som navn.
        let uten_navn = [String::new(), t.sesjon.clone(), t.id.clone()].contains(&t.sesjonsnavn);
        let navn = if uten_navn { start::sesjonsnavn(&mappe) } else { t.sesjonsnavn.clone() };
        let merke = agent::agent(t, None, false).map(|a| a.merke(u64::MAX));
        flytt.push(Flytt { samtale, mappe, navn, opptatt: matches!(merke, Some(Merke::Jobber | Merke::Spør)) });
    }
    let er_claude = |id: &str| claude_er.iter().any(|o| o.terminal.id == id);
    let stoppes: Vec<String> = terminaler
        .iter()
        .filter(|t| t.avsluttet.is_none() && !er_claude(&t.id))
        .map(|t| format!("{}  {}  {}", t.id, t.fanenavn(), med_tilde(&t.mappe)))
        .collect();

    let binær = medfølgende_binær();
    let mut ut = format!("Den nye kjernen er {}.\n", binær.display());
    if !flytt.is_empty() {
        ut += "\nStartes på nytt med samtalen sin:\n";
        for f in &flytt {
            let opptatt = if f.opptatt { "  (holder på nå, og avbrytes)" } else { "" };
            ut += &format!("  {}  {}{opptatt}\n", f.navn, med_tilde(&f.mappe));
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
    if env::var_os("NERDR_CORE_TERMINAL").is_some() {
        return fortsett_løsrevet();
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

fn fortsett_løsrevet() -> io::Result<()> {
    let mappe = nerdr_kjerne::datamappe().ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    std::fs::create_dir_all(&mappe)?;
    let logg = mappe.join("oppgrader.log");
    let fil = File::create(&logg)?;
    Command::new(env::current_exe()?)
        .args(["oppgrader", "--ja"])
        .env_remove("NERDR_CORE_TERMINAL")
        .stdin(Stdio::null())
        .stdout(fil.try_clone()?)
        .stderr(fil)
        // Kjernen stopper prosessgruppen til terminalen, ikke denne.
        .process_group(0)
        .spawn()?;
    skriv(&format!(
        "\nTerminalen du står i, stoppes også. Oppgraderingen fortsetter i bakgrunnen, og loggen er i {}.\n",
        med_tilde(&logg)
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

    let mut c = forbindelse_med(binær, true)?.ok_or_else(|| io::Error::other("den nye kjernen startet ikke"))?;
    let mut feil = 0;
    for f in flytt {
        // Uten `-n`, som ville gitt samtalen sesjonsnavnet som tittel.
        let valg = start::Valg { samtale: Some(&f.samtale), ..start::Valg::default() };
        let params = StartParams { session_name: Some(f.navn.clone()), ..start::claude(&f.mappe, valg) };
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
    fn pid_en_til_den_som_lytter_på_socketen() {
        let mappe = env::temp_dir().join(format!("nerdr-pid-{}", std::process::id()));
        std::fs::create_dir_all(&mappe).unwrap();
        let socket = mappe.join("s");
        let _lytter = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert_eq!(kjernens_pid(&socket).unwrap(), std::process::id() as i32);
        std::fs::remove_dir_all(mappe).unwrap();
    }
}
