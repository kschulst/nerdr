//! Å starte en Claude i kjernen: kommandoen, etikettene, navnet på sesjonen og
//! miljøet. Med en sesjon hver hører terminalene du lager ved siden av en
//! Claude, til den, og ikke til alle som jobber i samme mappe.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use nerdr_core_protocol::terminal::StartParams;

use crate::terminaler;

/// Alltid den samme mappa, så Claude Code bare spør første gang om du stoler
/// på den, og samtalene står samlet.
pub fn chatmappe() -> io::Result<PathBuf> {
    let mappe = crate::datamappe()
        .map(|d| d.join("chat"))
        .ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    fs::create_dir_all(&mappe)?;
    skriv_instruks(&mappe)?;
    Ok(mappe)
}

/// Skrives fra binæren, så instruksen følger versjonen av nerdr som starter chatten.
const INSTRUKS: &str = include_str!("chat.md");

fn skriv_instruks(mappe: &Path) -> io::Result<()> {
    let fil = mappe.join("CLAUDE.md");
    if fs::read_to_string(&fil).ok().as_deref() != Some(INSTRUKS) {
        fs::write(fil, INSTRUKS)?;
    }
    Ok(())
}

/// Navnet en ny sesjon ber om. Kjernen legger på `-2`, `-3` når det er tatt.
pub fn sesjonsnavn(mappe: &Path) -> String {
    mappe.file_name().map_or_else(|| "claude".into(), |n| n.to_string_lossy().into())
}

/// Kjernens eget miljø er fra da den startet, så en `PATH` eller et token du
/// har endret siden, kommer bare med herfra. Et navn kjernen ikke tar, ville
/// stoppe hele starten.
pub fn miljø() -> BTreeMap<String, String> {
    env::vars_os()
        .filter_map(|(navn, verdi)| Some((navn.into_string().ok()?, verdi.into_string().ok()?)))
        .filter(|(navn, _)| !navn.is_empty() && !navn.contains('='))
        .collect()
}

/// Hvordan Claude startes. Uten noe er det en ny samtale uten navn.
#[derive(Clone, Copy, Default)]
pub struct Valg<'a> {
    /// En tidligere samtale som fortsettes.
    pub samtale: Option<&'a str>,
    pub navn: Option<&'a str>,
    /// Den første meldingen.
    pub prompt: Option<&'a str>,
}

/// Argumentene til `terminal.start`. Et innlogget, interaktivt skall leser
/// oppstartsfila, så en `claude`-funksjon der virker, og argumentene når
/// `claude` som `"$@"` uten å siteres.
pub fn kommando(valg: Valg) -> Vec<String> {
    kommando_med(&brukerens_skall(), valg)
}

fn brukerens_skall() -> String {
    env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())
}

fn kommando_med(skall: &str, valg: Valg) -> Vec<String> {
    let mut ut: Vec<String> =
        [skall, "-l", "-i", "-c", r#"claude "$@""#, "claude"].into_iter().map(String::from).collect();
    if let Some(id) = valg.samtale {
        ut.extend(["--resume".into(), id.into()]);
    }
    if let Some(navn) = valg.navn {
        ut.extend(["-n".into(), navn.into()]);
    }
    ut.extend(valg.prompt.map(String::from));
    ut
}

/// En Claude i en ny sesjon. Uten navn heter sesjonen det samme som mappa.
pub fn claude(mappe: &Path, valg: Valg) -> StartParams {
    StartParams {
        command: kommando(valg),
        cwd: mappe.display().to_string(),
        labels: etiketter(true),
        session_name: Some(valg.navn.map_or_else(|| sesjonsnavn(mappe), String::from)),
        env: Some(miljø()),
        ..StartParams::default()
    }
}

/// Et skall i en sesjon som finnes.
pub fn skall(mappe: &Path, sesjon: &str) -> StartParams {
    StartParams {
        command: skallkommando(),
        cwd: mappe.display().to_string(),
        labels: etiketter(false),
        session: Some(sesjon.into()),
        env: Some(miljø()),
        ..StartParams::default()
    }
}

/// Etikettene på en terminal nerdr starter, for en Claude eller for en
/// fane med bare et skall.
pub fn etiketter(claude: bool) -> BTreeMap<String, String> {
    let mut etiketter = BTreeMap::from([(terminaler::STARTET.into(), "1".into())]);
    if claude {
        etiketter.insert(terminaler::CLAUDE.into(), "1".into());
    }
    etiketter
}

/// Argumentene til `terminal.start` for en fane med et vanlig skall.
pub fn skallkommando() -> Vec<String> {
    vec![brukerens_skall(), "-l".into()]
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn chat_mappa_får_instruksen_som_er_bygget_inn() {
        let mappe = env::temp_dir().join(format!("nerdr-chat-{}", std::process::id()));
        fs::create_dir_all(&mappe).unwrap();
        fs::write(mappe.join("CLAUDE.md"), "gammel").unwrap();
        skriv_instruks(&mappe).unwrap();
        assert_eq!(fs::read_to_string(mappe.join("CLAUDE.md")).unwrap(), INSTRUKS);
        fs::remove_dir_all(mappe).unwrap();
    }

    #[test]
    fn sesjonsnavnet_er_mappenavnet() {
        assert_eq!(sesjonsnavn(Path::new("/h/git/nit.æ")), "nit.æ");
        assert_eq!(sesjonsnavn(Path::new("/")), "claude");
    }

    #[test]
    fn miljøet_er_det_nerdr_har() {
        let m = miljø();
        assert_eq!(m.get("PATH").map(String::as_str), env::var("PATH").ok().as_deref());
        assert!(m.keys().all(|n| !n.is_empty() && !n.contains('=')));
    }

    #[test]
    fn kommandoen_gir_argumentene_uendret_til_claude() {
        let prompt = "it's $HOME, `ls` og \"to\"\nlinjer \\ ! *";
        let valg = Valg { samtale: Some("abc"), navn: Some("ticket 11"), prompt: Some(prompt) };
        let kommando = kommando_med("/bin/zsh", valg);
        assert_eq!(kommando[..4], ["/bin/zsh", "-l", "-i", "-c"]);
        let skript = kommando[4].replacen("claude", r"printf '%s\0'", 1);
        let ut = std::process::Command::new("sh").args(["-c", &skript]).args(&kommando[5..]).output().unwrap();
        let args: Vec<String> = String::from_utf8(ut.stdout).unwrap().split_terminator('\0').map(String::from).collect();
        assert_eq!(args, ["--resume", "abc", "-n", "ticket 11", prompt]);
        assert_eq!(kommando_med("sh", Valg::default()).len(), 6);
    }

    #[test]
    fn claude_får_sin_egen_sesjon_og_skallet_en_som_finnes() {
        let c = claude(Path::new("/h/nerdr"), Valg::default());
        assert_eq!((c.cwd.as_str(), c.session_name.as_deref(), c.session.as_deref()), ("/h/nerdr", Some("nerdr"), None));
        assert!(c.labels.contains_key(terminaler::CLAUDE));
        let navngitt = claude(Path::new("/h/nerdr"), Valg { navn: Some("ticket 11"), ..Valg::default() });
        assert_eq!(navngitt.session_name.as_deref(), Some("ticket 11"));

        let s = skall(Path::new("/h/nerdr"), "s2");
        assert_eq!((s.session.as_deref(), s.session_name.as_deref()), (Some("s2"), None));
        assert!(!s.labels.contains_key(terminaler::CLAUDE));
    }
}
