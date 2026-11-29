//! Å starte en Claude i kjernen: kommandoen, etikettene og et ledig navn på
//! sesjonen. Med en sesjon hver hører terminalene du lager ved siden av en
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

/// Punktum og kolon er skilletegn i tmux-targets, så de byttes ut, og navnet
/// kan skrives i en kommando uten anførselstegn.
pub fn sesjonsnavn(mappe: &Path) -> String {
    let navn = mappe.file_name().map_or_else(|| "claude".into(), |n| n.to_string_lossy());
    navn.replace(['.', ':'], "-")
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
pub fn etiketter(sesjon: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(terminaler::SESJON.into(), sesjon.into()), (terminaler::CLAUDE.into(), "1".into())])
}

/// Argumentene til `terminal.start` for en fane med et vanlig skall.
pub fn skallkommando() -> Vec<String> {
    let skall = env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    vec![skall, "-l".into()]
}

/// En fane hører til sesjonen, men er ikke en Claude.
pub fn skalletiketter(sesjon: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(terminaler::SESJON.into(), sesjon.into())])
}

/// Navnet til mappa, med `-2`, `-3` og så videre til det ikke er tatt.
pub fn ledig_sesjonsnavn(mappe: &Path, tatt: &[&str]) -> String {
    let navn = sesjonsnavn(mappe);
    (1..).map(|n| if n == 1 { navn.clone() } else { format!("{navn}-{n}") }).find(|n| !tatt.contains(&n.as_str())).expect("uendelig iterator")
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn sesjonsnavn_uten_skilletegn() {
        assert_eq!(sesjonsnavn(Path::new("/h/git/nit.æ")), "nit-æ");
        assert_eq!(sesjonsnavn(Path::new("/h/git/a:b")), "a-b");
        assert_eq!(sesjonsnavn(Path::new("/")), "claude");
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
    fn etikettene_har_sesjon_og_claude() {
        let e = etiketter("nerdr-2");
        assert_eq!(e.get(terminaler::SESJON).map(String::as_str), Some("nerdr-2"));
        assert!(e.contains_key(terminaler::CLAUDE));
    }

    #[test]
    fn en_skallfane_har_sesjonen_men_ikke_claude() {
        let e = skalletiketter("nerdr");
        assert_eq!(e.get(terminaler::SESJON).map(String::as_str), Some("nerdr"));
        assert!(!e.contains_key(terminaler::CLAUDE));
        assert_eq!(skallkommando()[1..], ["-l"]);
    }

    #[test]
    fn navnet_hopper_over_dem_som_er_tatt() {
        let mappe = Path::new("/h/git/api");
        assert_eq!(ledig_sesjonsnavn(mappe, &[]), "api");
        assert_eq!(ledig_sesjonsnavn(mappe, &["api", "api-2", "annet"]), "api-3");
        assert_eq!(ledig_sesjonsnavn(mappe, &["api-2"]), "api");
    }
}
