//! Claude-ene som kjører, og tilstanden deres, lest fra registeret Claude Code selv
//! skriver i `~/.claude/sessions/<pid>.json`.
//!
//! Formatet er internt i Claude Code og ikke dokumentert. Felt som mangler
//! eller har ukjente verdier, gir ingen tilstand framfor en feil.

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
    #[serde(default)]
    updated_at: u64,
    status_updated_at: Option<u64>,
    session_id: Option<String>,
    kind: Option<String>,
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

fn lever(pid: &str) -> bool {
    pid.chars().all(|c| c.is_ascii_digit())
        && Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tester {
    use super::*;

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
}
