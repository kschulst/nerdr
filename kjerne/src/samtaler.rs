//! Tidligere samtaler, lest fra transkriptene Claude Code skriver i
//! `~/.claude/projects/<mappe>/<id>.jsonl`.
//!
//! Formatet er internt og ikke dokumentert. Claude Code skriver tittelen og
//! mappa på nytt nær slutten av fila etter hver tur, så bare halen leses.
//! Filene kan bli flere megabyte.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

const HALE: u64 = 256 * 1024;

#[derive(Debug, PartialEq)]
pub struct Samtale {
    pub id: String,
    pub mappe: PathBuf,
    pub tittel: String,
    pub endret: SystemTime,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Linje {
    #[serde(rename = "type")]
    type_: Option<String>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    last_prompt: Option<String>,
    cwd: Option<PathBuf>,
}

/// De `antall` sist endrede samtalene i `katalog` (`~/.claude/projects`),
/// nyest først, uten dem i `utenom`. Samtaler uten en mappe som finnes, tas
/// ikke med, siden de ikke kan fortsettes der, og heller ikke samtaler uten
/// en eneste melding.
pub fn siste(katalog: &Path, antall: usize, utenom: &HashSet<String>) -> Vec<Samtale> {
    let mut filer: Vec<(SystemTime, String, PathBuf)> = fs::read_dir(katalog)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|prosjekt| fs::read_dir(prosjekt.path()).ok())
        .flatten()
        .flatten()
        .filter_map(|fil| {
            let sti = fil.path();
            let id = sti.file_name()?.to_str()?.strip_suffix(".jsonl")?.to_string();
            let endret = fil.metadata().ok()?.modified().ok()?;
            Some((endret, id, sti))
        })
        .filter(|(_, id, _)| gyldig_id(id) && !utenom.contains(id))
        .collect();
    filer.sort_by_key(|f| Reverse(f.0));

    filer.into_iter().filter_map(|(endret, id, sti)| samtale(&sti, id, endret)).take(antall).collect()
}

/// Id-en blir en del av en sti, og skrives inn i skallet etter
/// `claude --resume`.
pub fn gyldig_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Samtalen med `id`, uansett hvor gammel den er.
pub fn finn(katalog: &Path, id: &str) -> Option<Samtale> {
    if !gyldig_id(id) {
        return None;
    }
    fs::read_dir(katalog).ok()?.flatten().find_map(|prosjekt| {
        let sti = prosjekt.path().join(format!("{id}.jsonl"));
        let endret = fs::metadata(&sti).ok()?.modified().ok()?;
        samtale(&sti, id.to_string(), endret)
    })
}

/// Fila til samtalen med `id`, i hvilken som helst prosjektmappe.
pub fn fil(katalog: &Path, id: &str) -> Option<PathBuf> {
    if !gyldig_id(id) {
        return None;
    }
    fs::read_dir(katalog).ok()?.flatten().map(|p| p.path().join(format!("{id}.jsonl"))).find(|s| s.is_file())
}

/// Første linje av det siste Claude skrev til deg, uten markdown-tegnene.
/// Agenter Claude har startet, skriver i samme fil, men det er ikke til deg.
pub fn siste_svar(sti: &Path) -> Option<String> {
    let tekst = hale(sti)?;
    let svar = tekst.lines().rev().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find_map(|v| {
        if v["type"] != "assistant" || v["isSidechain"] == true {
            return None;
        }
        v["message"]["content"].as_array()?.iter().rev().find(|c| c["type"] == "text")?["text"].as_str().map(str::to_string)
    })?;
    svar.lines().map(uten_markdown).find(|l| !l.is_empty())
}

fn uten_markdown(linje: &str) -> String {
    let linje = linje.trim().trim_start_matches('#').trim_start();
    let linje = ["- ", "* ", "> "].iter().find_map(|p| linje.strip_prefix(p)).unwrap_or(linje);
    linje.replace("**", "").replace('`', "").trim().to_string()
}

fn samtale(sti: &Path, id: String, endret: SystemTime) -> Option<Samtale> {
    let (mappe, tittel) = tolk(&hale(sti)?)?;
    mappe.is_dir().then_some(Samtale { id, mappe, tittel, endret })
}

/// Mappene Claude Code har kjørt i, sist brukt først. Hver mappe i `katalog`
/// hører til én mappe, og den står i den nyeste samtalen der. Mapper som ikke
/// finnes lenger, er ikke med.
pub fn mapper(katalog: &Path) -> Vec<PathBuf> {
    let mut mapper: Vec<(SystemTime, PathBuf)> = fs::read_dir(katalog)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|prosjekt| {
            let (endret, sti) = fs::read_dir(prosjekt.path())
                .ok()?
                .flatten()
                .filter(|fil| fil.path().extension().is_some_and(|e| e == "jsonl"))
                .filter_map(|fil| Some((fil.metadata().ok()?.modified().ok()?, fil.path())))
                .max()?;
            let mappe = hale(&sti)?.lines().rev().find_map(|l| serde_json::from_str::<Linje>(l).ok()?.cwd)?;
            mappe.is_dir().then_some((endret, mappe))
        })
        .collect();
    mapper.sort_by_key(|m| Reverse(m.0));
    let mut sett = HashSet::new();
    mapper.into_iter().map(|(_, m)| m).filter(|m| sett.insert(m.clone())).collect()
}

fn hale(sti: &Path) -> Option<String> {
    let mut fil = File::open(sti).ok()?;
    let lengde = fil.metadata().ok()?.len();
    let fra = lengde.saturating_sub(HALE);
    fil.seek(SeekFrom::Start(fra)).ok()?;
    let mut bytes = Vec::new();
    fil.read_to_end(&mut bytes).ok()?;
    let tekst = String::from_utf8_lossy(&bytes);
    // Midt i fila er første linje bare en bit, og den hoppes over.
    Some(if fra > 0 { tekst.split_once('\n').map_or("", |(_, r)| r).to_string() } else { tekst.into_owned() })
}

/// Tittelen er den brukeren har gitt, ellers den Claude har laget, ellers
/// siste melding. Den siste av hver gjelder.
fn tolk(tekst: &str) -> Option<(PathBuf, String)> {
    let (mut mappe, mut egen, mut ai, mut melding) = (None, None, None, None);
    for linje in tekst.lines().filter_map(|l| serde_json::from_str::<Linje>(l).ok()) {
        mappe = linje.cwd.or(mappe);
        match linje.type_.as_deref() {
            Some("custom-title") => egen = linje.custom_title.or(egen),
            Some("ai-title") => ai = linje.ai_title.or(ai),
            Some("last-prompt") => melding = linje.last_prompt.or(melding),
            _ => {}
        }
    }
    let melding = melding.and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string));
    Some((mappe?, egen.or(ai).or(melding)?))
}

#[cfg(test)]
mod tester {
    use super::*;
    use std::time::Duration;

    #[test]
    fn egen_tittel_vinner_over_den_claude_laget() {
        let t = r#"{"type":"user","cwd":"/a/nerdr","message":{}}
{"type":"ai-title","aiTitle":"Første"}
{"type":"custom-title","customTitle":"Min tittel"}
{"type":"ai-title","aiTitle":"Andre"}"#;
        assert_eq!(tolk(t), Some(("/a/nerdr".into(), "Min tittel".into())));
    }

    #[test]
    fn uten_tittel_brukes_første_linje_av_siste_melding() {
        let t = "{\"type\":\"last-prompt\",\"lastPrompt\":\"\\n  Fiks testene\\nog mer\",\"cwd\":\"/a\"}";
        assert_eq!(tolk(t), Some(("/a".into(), "Fiks testene".into())));
    }

    #[test]
    fn uten_mappe_eller_uten_meldinger_gir_ingenting() {
        assert_eq!(tolk(r#"{"type":"ai-title","aiTitle":"Uten mappe"}"#), None);
        assert_eq!(tolk(r#"{"type":"user","cwd":"/a"}
{"type":"last-prompt"}"#), None);
    }

    #[test]
    fn siste_svar_er_første_linje_av_siste_tekst_fra_claude() {
        let rot = std::env::temp_dir().join(format!("nerdr-svar-{}", std::process::id()));
        let prosjekt = rot.join("-a-nerdr");
        fs::create_dir_all(&prosjekt).unwrap();
        let sti = prosjekt.join("abc.jsonl");
        let linjer = [
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Gammelt svar"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"\n## **Ferdig**: `cargo test` er grønn\nMer"},{"type":"tool_use"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"Fra en agent"}]}}"#,
            r#"{"type":"user","message":{"content":"halla"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use"}]}}"#,
        ];
        fs::write(&sti, linjer.join("\n")).unwrap();
        assert_eq!(fil(&rot, "abc"), Some(sti.clone()));
        assert_eq!(fil(&rot, "../abc"), None);
        assert_eq!(siste_svar(&sti).as_deref(), Some("Ferdig: cargo test er grønn"));
        fs::remove_dir_all(rot).unwrap();
    }

    #[test]
    fn nyest_først_uten_dem_som_kjører() {
        let rot = std::env::temp_dir().join(format!("nerdr-samtaler-{}", std::process::id()));
        let prosjekt = rot.join("-a-nerdr");
        fs::create_dir_all(&prosjekt).unwrap();
        let mappe = rot.display().to_string();
        let skriv = |id: &str, tittel: &str, sekunder: u64| {
            let sti = prosjekt.join(format!("{id}.jsonl"));
            let linjer = format!("{{\"cwd\":\"{mappe}\"}}\n{{\"type\":\"ai-title\",\"aiTitle\":\"{tittel}\"}}\n");
            fs::write(&sti, linjer).unwrap();
            let tid = SystemTime::UNIX_EPOCH + Duration::from_secs(sekunder);
            File::options().write(true).open(&sti).unwrap().set_modified(tid).unwrap();
        };
        skriv("gammel", "Gammel", 100);
        skriv("ny", "Ny", 300);
        skriv("kjører", "Kjører", 200);
        skriv("rart; navn", "Rart navn", 400);

        let titler: Vec<_> = siste(&rot, 10, &HashSet::from(["kjører".to_string()]))
            .into_iter()
            .map(|s| s.tittel)
            .collect();
        assert_eq!(titler, ["Ny", "Gammel"]);
        assert_eq!(finn(&rot, "gammel").map(|s| s.tittel).as_deref(), Some("Gammel"));
        assert_eq!(finn(&rot, "../-a-nerdr/ny"), None);
        fs::remove_dir_all(rot).unwrap();
    }

    #[test]
    fn mappene_sist_brukt_først_også_uten_meldinger() {
        let rot = std::env::temp_dir().join(format!("nerdr-mapper-{}", std::process::id()));
        let skriv = |prosjekt: &str, id: &str, mappe: &Path, sekunder: u64| {
            fs::create_dir_all(rot.join(prosjekt)).unwrap();
            fs::create_dir_all(mappe).unwrap();
            let sti = rot.join(prosjekt).join(format!("{id}.jsonl"));
            fs::write(&sti, format!("{{\"type\":\"user\",\"cwd\":\"{}\"}}\n", mappe.display())).unwrap();
            let tid = SystemTime::UNIX_EPOCH + Duration::from_secs(sekunder);
            File::options().write(true).open(&sti).unwrap().set_modified(tid).unwrap();
        };
        let (a, b) = (rot.join("mapper/a"), rot.join("mapper/b"));
        skriv("-a", "1", &a, 100);
        skriv("-a", "2", &a, 300);
        skriv("-b", "1", &b, 200);
        skriv("-borte", "1", &rot.join("mapper/borte"), 400);
        fs::remove_dir(rot.join("mapper/borte")).unwrap();

        assert_eq!(mapper(&rot), [a, b]);
        fs::remove_dir_all(rot).unwrap();
    }
}
