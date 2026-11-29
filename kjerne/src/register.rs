//! Claude-ene som kjører, og tilstanden deres, lest fra registeret Claude Code selv
//! skriver i `~/.claude/sessions/<pid>.json`.
//!
//! Formatet er internt i Claude Code og ikke dokumentert. Felt som mangler
//! eller har ukjente verdier, gir ingen tilstand framfor en feil.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tilstand {
    Spør,
    Jobber,
    Klar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claude {
    /// `None` når Claude melder en status nerdr ikke kjenner.
    pub tilstand: Option<Tilstand>,
    /// Millisekunder siden 1970.
    pub endret: u64,
    pub mappe: Option<PathBuf>,
    /// Samtalen som kjører, som i `claude --resume <id>`.
    pub samtale: Option<String>,
}

/// Det registeret vet om en Claude som kjernen ikke vet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Samtale {
    pub id: String,
    /// Når statusen sist endret seg, i millisekunder siden 1970.
    pub endret: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Oppføring {
    /// `sesjon:@vindu.%pane`, satt når Claude kjører i tmux.
    tmux: Option<String>,
    status: Option<String>,
    #[serde(default)]
    updated_at: u64,
    status_updated_at: Option<u64>,
    cwd: Option<PathBuf>,
    session_id: Option<String>,
    kind: Option<String>,
}

/// Pane-id → Claude for hver Claude som kjører i tmux.
pub fn les(katalog: &Path) -> HashMap<String, Claude> {
    let mut nyest: HashMap<String, (u64, Claude)> = HashMap::new();
    let Ok(filer) = fs::read_dir(katalog) else { return HashMap::new() };
    for fil in filer.flatten() {
        let sti = fil.path();
        if sti.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some((pane, oppdatert, claude)) = fs::read_to_string(&sti).ok().and_then(|t| tolk(&t)) else {
            continue;
        };
        // En Claude som krasjet, lar fila ligge igjen, og pane-id-en kan være
        // tatt i bruk på nytt. Den sist oppdaterte vinner.
        if nyest.get(&pane).is_none_or(|(t, _)| oppdatert > *t) {
            nyest.insert(pane, (oppdatert, claude));
        }
    }
    nyest.into_iter().map(|(pane, (_, claude))| (pane, claude)).collect()
}

/// Claude-ene du bruker utenfor tmux, som i en vanlig terminalfane. En som
/// krasjet, lar fila ligge igjen, så prosessen i filnavnet må leve.
pub fn utenfor_tmux(katalog: &Path) -> usize {
    let Ok(filer) = fs::read_dir(katalog) else { return 0 };
    filer
        .flatten()
        .filter(|fil| {
            let sti = fil.path();
            let Some(pid) = sti.file_stem().and_then(|s| s.to_str()) else { return false };
            sti.extension().is_some_and(|e| e == "json")
                && fs::read_to_string(&sti).is_ok_and(|t| utenfor(&t))
                && lever(pid)
        })
        .count()
}

/// Samtalen til Claude-en med denne pid-en. Claude Code skriver fila også
/// utenfor tmux.
pub fn samtale(katalog: &Path, pid: u32) -> Option<Samtale> {
    let tekst = fs::read_to_string(katalog.join(format!("{pid}.json"))).ok()?;
    let o: Oppføring = serde_json::from_str(&tekst).ok()?;
    Some(Samtale { id: o.session_id?, endret: o.status_updated_at.or(Some(o.updated_at)) })
}

/// Levende, interaktive Claude-er i registeret som ingen terminal i kjernen
/// har. En som krasjet, lar fila ligge igjen, så prosessen må leve.
pub fn utenfor_kjernen(katalog: &Path, kjente_pid: &[u32]) -> usize {
    let Ok(filer) = fs::read_dir(katalog) else { return 0 };
    filer
        .flatten()
        .filter(|fil| {
            let sti = fil.path();
            let Some(pid) = sti.file_stem().and_then(|s| s.to_str()) else { return false };
            sti.extension().is_some_and(|e| e == "json")
                && pid.parse::<u32>().is_ok_and(|p| !kjente_pid.contains(&p))
                && fs::read_to_string(&sti).is_ok_and(|t| interaktiv(&t))
                && lever(pid)
        })
        .count()
}

fn interaktiv(tekst: &str) -> bool {
    serde_json::from_str::<Oppføring>(tekst).is_ok_and(|o| o.kind.as_deref().is_none_or(|k| k == "interactive"))
}

/// Andre verdier av `kind` enn `interactive` telles ikke, siden nerdr ikke vet
/// hva de er.
fn utenfor(tekst: &str) -> bool {
    serde_json::from_str::<Oppføring>(tekst)
        .is_ok_and(|o| o.tmux.is_none() && o.kind.as_deref().is_none_or(|k| k == "interactive"))
}

fn lever(pid: &str) -> bool {
    pid.chars().all(|c| c.is_ascii_digit())
        && Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

fn tolk(tekst: &str) -> Option<(String, u64, Claude)> {
    let o: Oppføring = serde_json::from_str(tekst).ok()?;
    let tmux = o.tmux?;
    let (_, pane) = tmux.rsplit_once('.')?;
    let tilstand = match o.status.as_deref() {
        Some("waiting") => Some(Tilstand::Spør),
        Some("busy") => Some(Tilstand::Jobber),
        // `shell` er ferdig ved prompten med et skall som kjører i bakgrunnen.
        Some("idle" | "shell") => Some(Tilstand::Klar),
        _ => None,
    };
    let endret = o.status_updated_at.unwrap_or(o.updated_at);
    Some((pane.to_string(), o.updated_at, Claude { tilstand, endret, mappe: o.cwd, samtale: o.session_id }))
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn leser_pane_og_tilstand() {
        let t = r#"{"pid":1,"tmux":"nerdr:@7.%37","status":"waiting","cwd":"/a/nerdr","updatedAt":5,"statusUpdatedAt":3,"sessionId":"abc"}"#;
        let claude =
            Claude { tilstand: Some(Tilstand::Spør), endret: 3, mappe: Some("/a/nerdr".into()), samtale: Some("abc".into()) };
        assert_eq!(tolk(t), Some(("%37".into(), 5, claude)));
        let uten = r#"{"tmux":"a:@1.%2","status":"idle","updatedAt":5}"#;
        assert_eq!(tolk(uten).map(|(_, _, s)| s.endret), Some(5));
    }

    #[test]
    fn utenfor_tmux_er_interaktive_uten_tmux() {
        assert!(utenfor(r#"{"kind":"interactive","status":"idle"}"#));
        assert!(utenfor(r#"{"status":"idle"}"#));
        assert!(!utenfor(r#"{"kind":"interactive","tmux":"a:@1.%2"}"#));
        assert!(!utenfor(r#"{"kind":"print"}"#));
        assert!(lever(&std::process::id().to_string()));
        assert!(!lever("1; ls"));
    }

    #[test]
    fn samtalen_slås_opp_på_pid_også_uten_tmux() {
        let katalog = std::env::temp_dir().join(format!("nerdr-samtale-{}", std::process::id()));
        fs::create_dir_all(&katalog).unwrap();
        fs::write(katalog.join("5.json"), r#"{"status":"idle","updatedAt":10,"statusUpdatedAt":8,"sessionId":"abc"}"#).unwrap();
        fs::write(katalog.join("6.json"), r#"{"status":"idle","updatedAt":10}"#).unwrap();
        assert_eq!(samtale(&katalog, 5), Some(Samtale { id: "abc".into(), endret: Some(8) }));
        assert_eq!(samtale(&katalog, 6), None);
        assert_eq!(samtale(&katalog, 7), None);
        fs::remove_dir_all(katalog).unwrap();
    }

    #[test]
    fn utenfor_kjernen_teller_levende_uten_terminal() {
        let katalog = std::env::temp_dir().join(format!("nerdr-utenfor-{}", std::process::id()));
        fs::create_dir_all(&katalog).unwrap();
        let meg = std::process::id();
        fs::write(katalog.join(format!("{meg}.json")), r#"{"kind":"interactive"}"#).unwrap();
        fs::write(katalog.join("4000000000.json"), r#"{"kind":"interactive"}"#).unwrap();
        assert_eq!(utenfor_kjernen(&katalog, &[]), 1);
        assert_eq!(utenfor_kjernen(&katalog, &[meg]), 0);
        fs::write(katalog.join(format!("{meg}.json")), r#"{"kind":"print"}"#).unwrap();
        assert_eq!(utenfor_kjernen(&katalog, &[]), 0);
        fs::remove_dir_all(katalog).unwrap();
    }

    #[test]
    fn uten_tmux_gir_ingenting() {
        assert_eq!(tolk(r#"{"status":"busy"}"#), None);
        assert_eq!(tolk("ikke json"), None);
    }

    #[test]
    fn ukjent_status_gir_claude_uten_tilstand() {
        let tilstand = |t| tolk(t).map(|(_, _, c)| c.tilstand);
        assert_eq!(tilstand(r#"{"tmux":"a:@1.%2","status":"ny-verdi"}"#), Some(None));
        assert_eq!(tilstand(r#"{"tmux":"a:@1.%2"}"#), Some(None));
        assert_eq!(tilstand(r#"{"tmux":"a:@1.%2","status":"shell"}"#), Some(Some(Tilstand::Klar)));
    }

    #[test]
    fn sist_oppdaterte_vinner_når_panen_er_delt() {
        let katalog = std::env::temp_dir().join(format!("nerdr-register-{}", std::process::id()));
        fs::create_dir_all(&katalog).unwrap();
        fs::write(katalog.join("1.json"), r#"{"tmux":"a:@1.%2","status":"idle","updatedAt":10}"#).unwrap();
        fs::write(katalog.join("2.json"), r#"{"tmux":"b:@3.%2","status":"busy","updatedAt":20}"#).unwrap();
        fs::write(katalog.join("2.key"), "hemmelig").unwrap();

        let jobber = Claude { tilstand: Some(Tilstand::Jobber), endret: 20, mappe: None, samtale: None };
        assert_eq!(les(&katalog), HashMap::from([("%2".to_string(), jobber)]));
        fs::remove_dir_all(katalog).unwrap();
    }
}
