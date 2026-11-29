//! Å starte en Claude i kjernen: kommandoen, etikettene, navnet på sesjonen og
//! miljøet. Med en sesjon hver hører terminalene du lager ved siden av en
//! Claude, til den, og ikke til alle som jobber i samme mappe.
//!
//! Kommandoen går gjennom et innlogget, interaktivt skall, så en
//! `claude`-funksjon i oppstartsfila blir med.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use crate::terminaler;

/// Alltid den samme mappa, så Claude Code bare spør første gang om du stoler
/// på den, og samtalene står samlet.
pub fn chatmappe() -> io::Result<PathBuf> {
    let mappe = crate::datamappe()
        .map(|d| d.join("chat"))
        .ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    fs::create_dir_all(&mappe)?;
    Ok(mappe)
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
    let skall = env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    kommando_med(&skall, valg)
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

/// Etikettene på en terminal nerdr starter for en Claude.
pub fn etiketter() -> BTreeMap<String, String> {
    BTreeMap::from([(terminaler::STARTET.into(), "1".into()), (terminaler::CLAUDE.into(), "1".into())])
}

/// Argumentene til `terminal.start` for en fane med et vanlig skall.
pub fn skallkommando() -> Vec<String> {
    let skall = env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    vec![skall, "-l".into()]
}

/// En fane er startet av nerdr, men er ikke en Claude.
pub fn skalletiketter() -> BTreeMap<String, String> {
    BTreeMap::from([(terminaler::STARTET.into(), "1".into())])
}

#[cfg(test)]
mod tester {
    use super::*;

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
    fn en_claude_og_en_skallfane_er_startet_av_nerdr_og_bare_claude_er_claude() {
        assert!(etiketter().contains_key(terminaler::STARTET) && etiketter().contains_key(terminaler::CLAUDE));
        assert!(skalletiketter().contains_key(terminaler::STARTET) && !skalletiketter().contains_key(terminaler::CLAUDE));
        assert_eq!(skallkommando()[1..], ["-l"]);
    }
}
