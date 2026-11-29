//! Å starte en Claude i tmux, i en ny sesjon med navnet til mappa. Finnes den,
//! får den nye et nummer etter navnet, `nerdr-2`. Med en sesjon hver hører
//! vinduene du lager ved siden av en Claude, til den, og ikke til alle som
//! jobber i samme mappe.
//!
//! Vinduet starter med et skall, og `claude` skrives inn i det. Kjørt av tmux
//! går den gjennom `sh -c` eller `zsh -c`, som ikke leser skallets
//! oppstartsfil, og en `claude`-funksjon der ville blitt hoppet over.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use crate::kontroll::sitat;
use crate::{paner, terminaler, tmux};

/// Alltid den samme mappa, så Claude Code bare spør første gang om du stoler
/// på den, og samtalene står samlet.
pub fn chatmappe() -> io::Result<PathBuf> {
    let mappe = chatmappe_i(env::var_os("XDG_DATA_HOME"), env::var_os("HOME"))
        .ok_or_else(|| io::Error::other("fant ikke hjemmemappa"))?;
    fs::create_dir_all(&mappe)?;
    Ok(mappe)
}

/// En relativ `XDG_DATA_HOME` er ugyldig etter spesifikasjonen.
fn chatmappe_i(xdg: Option<OsString>, hjem: Option<OsString>) -> Option<PathBuf> {
    let data = xdg.map(PathBuf::from).filter(|p| p.is_absolute());
    let data = data.or_else(|| hjem.filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("nerdr/chat"))
}

/// Punktum og kolon er skilletegn i tmux-targets, og tmux bytter dem ut selv.
/// Da ville navnet ikke funnet sesjonen igjen.
pub fn sesjonsnavn(mappe: &Path) -> String {
    let navn = mappe.file_name().map_or_else(|| "claude".into(), |n| n.to_string_lossy());
    navn.replace(['.', ':'], "-")
}

/// En feil som ikke er at navnet er tatt, kommer igjen for hvert navn, og
/// skal ikke gi kommandoer til tmux i det uendelige.
pub const MAKS_FORSØK: u32 = 100;

/// Navnet i forsøk nummer `forsøk`, som starter på 1.
pub fn nummerert(navn: &str, forsøk: u32) -> String {
    if forsøk <= 1 { navn.into() } else { format!("{navn}-{forsøk}") }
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

/// Det som skrives inn i skallet. Navnet og prompten står i enkle
/// anførselstegn, så skallet ikke tolker noe i dem.
pub fn claude(valg: Valg) -> String {
    let mut ut = String::from("claude");
    if let Some(id) = valg.samtale {
        ut += &format!(" --resume {id}");
    }
    if let Some(navn) = valg.navn {
        ut += &format!(" -n {}", sitat(navn));
    }
    if let Some(prompt) = valg.prompt {
        ut += &format!(" {}", sitat(prompt));
    }
    ut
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

/// Navnet til mappa, med `-2`, `-3` og så videre til det ikke er tatt.
pub fn ledig_sesjonsnavn(mappe: &Path, tatt: &[&str]) -> String {
    let navn = sesjonsnavn(mappe);
    (1..).map(|n| nummerert(&navn, n)).find(|n| !tatt.contains(&n.as_str())).expect("uendelig iterator")
}

/// Svarer med pane-id-en, eller med en feil når sesjonen finnes.
pub fn ny_sesjon(navn: &str, mappe: &Path) -> Vec<String> {
    let mappe = mappe.to_string_lossy();
    ["new-session", "-d", "-s", navn, "-c", &mappe, "-P", "-F", "#{pane_id}"].map(String::from).to_vec()
}

/// Så nerdr vet at sesjonen er dens egen, og kan lukke den når Claude-en er
/// borte.
pub fn merk(pane: &str) -> Vec<String> {
    ["set-option", "-t", pane, paner::FRA_NERDR, "1"].map(String::from).to_vec()
}

pub fn skriv_inn(pane: &str, claude: &str) -> [Vec<String>; 2] {
    [
        ["send-keys", "-t", pane, "-l", claude].map(String::from).to_vec(),
        ["send-keys", "-t", pane, "Enter"].map(String::from).to_vec(),
    ]
}

/// Starter Claude med enkeltstående tmux-kommandoer, og gir sesjonsnavnet og
/// pane-id-en.
pub fn start(socket: Option<&str>, mappe: &Path, valg: Valg) -> io::Result<(String, String)> {
    let mappenavn = sesjonsnavn(mappe);
    let mut forsøk = 1;
    let (navn, pane) = loop {
        let navn = nummerert(&mappenavn, forsøk);
        match tmux::kjør(socket, &ny_sesjon(&navn, mappe)) {
            Ok(pane) => break (navn, pane),
            Err(feil) if feil.kind() == io::ErrorKind::NotFound || forsøk >= MAKS_FORSØK => return Err(feil),
            Err(_) => forsøk += 1,
        }
    };
    tmux::kjør(socket, &merk(&pane))?;
    for kommando in skriv_inn(&pane, &claude(valg)) {
        tmux::kjør(socket, &kommando)?;
    }
    Ok((navn, pane))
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

    /// Kjører kommandoen i `sh` med `printf` i stedet for `claude`, og gir
    /// argumentene slik `claude` ville fått dem.
    fn argumenter(kommando: &str) -> Vec<String> {
        let kommando = kommando.replacen("claude", r"printf '%s\0'", 1);
        let ut = std::process::Command::new("sh").args(["-c", &kommando]).output().unwrap();
        String::from_utf8(ut.stdout).unwrap().split_terminator('\0').map(String::from).collect()
    }

    #[test]
    fn navn_og_prompt_kommer_fram_som_de_er() {
        let prompt = "it's $HOME, `ls` og \"to\"\nlinjer \\ ! *";
        let kommando = claude(Valg { navn: Some("ticket 11 postadresse"), prompt: Some(prompt), ..Valg::default() });
        assert_eq!(argumenter(&kommando), ["-n", "ticket 11 postadresse", prompt]);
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
    fn navnet_hopper_over_dem_som_er_tatt() {
        let mappe = Path::new("/h/git/api");
        assert_eq!(ledig_sesjonsnavn(mappe, &[]), "api");
        assert_eq!(ledig_sesjonsnavn(mappe, &["api", "api-2", "annet"]), "api-3");
        assert_eq!(ledig_sesjonsnavn(mappe, &["api-2"]), "api");
    }

    #[test]
    fn en_tidligere_samtale_fortsettes_med_resume() {
        assert_eq!(claude(Valg::default()), "claude");
        assert_eq!(claude(Valg { samtale: Some("abc-123"), ..Valg::default() }), "claude --resume abc-123");
    }

    #[test]
    fn chatmappa_er_under_xdg_data_home_ellers_under_hjemmemappa() {
        let s = |s: &str| Some(OsString::from(s));
        assert_eq!(chatmappe_i(s("/data"), s("/h")), Some(PathBuf::from("/data/nerdr/chat")));
        assert_eq!(chatmappe_i(None, s("/h")), Some(PathBuf::from("/h/.local/share/nerdr/chat")));
        assert_eq!(chatmappe_i(s("relativ"), s("/h")), Some(PathBuf::from("/h/.local/share/nerdr/chat")));
        assert_eq!(chatmappe_i(None, s("")), None);
        assert_eq!(sesjonsnavn(&chatmappe_i(None, s("/h")).unwrap()), "chat");
    }

    #[test]
    fn første_forsøk_er_navnet_til_mappa_og_de_neste_får_nummer() {
        assert_eq!(nummerert("api", 1), "api");
        assert_eq!(nummerert("api", 2), "api-2");
    }
}
