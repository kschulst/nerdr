//! Den siste releasen på GitHub, for varselet om en ny versjon. Det er det eneste
//! nettverkskallet nerdr gjør, og bare når du har slått det på.

use std::io;
use std::process::Command;

pub const REPO: &str = "nicolayro/nerdr";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub versjon: String,
    pub notater: Vec<String>,
}

/// Med `curl`, som finnes på hver Mac, i stedet for en HTTP-klient i avhengighetene.
pub fn siste() -> io::Result<Release> {
    let ut = Command::new("curl")
        .args(["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json"])
        .arg(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .output()?;
    if !ut.status.success() {
        return Err(io::Error::other(format!("curl: {}", String::from_utf8_lossy(&ut.stderr).trim())));
    }
    les(&String::from_utf8_lossy(&ut.stdout)).ok_or_else(|| io::Error::other("svaret fra GitHub hadde ingen versjon"))
}

fn les(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let versjon = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    deler(&versjon)?;
    Some(Release { versjon, notater: notater(v["body"].as_str().unwrap_or_default()) })
}

/// Punktene i notatene, uten markdown, siden kortet viser ren tekst.
fn notater(tekst: &str) -> Vec<String> {
    tekst
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- "))
        .map(|l| l.replace(['`', '*'], ""))
        .collect()
}

fn deler(versjon: &str) -> Option<(u64, u64, u64)> {
    let mut d = versjon.split('.').map(|s| s.parse::<u64>().ok());
    let svar = (d.next()??, d.next()??, d.next()??);
    d.next().is_none().then_some(svar)
}

/// En versjon som ikke kan leses, er aldri nyere.
pub fn nyere(versjon: &str, enn: &str) -> bool {
    matches!((deler(versjon), deler(enn)), (Some(a), Some(b)) if a > b)
}

/// Kommandoen som installerer den siste releasen over den som er der.
pub fn installer_kommando() -> String {
    format!("curl -fsSL https://github.com/{REPO}/releases/latest/download/installer.sh | sh")
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn versjonen_og_punktene_fra_releasen() {
        let json = r#"{"tag_name":"v0.16.0","body":"**Nytt**\n\n- `Cmd+K` starter en Claude.\n- Varsel om ny versjon.\n\n**Rettet**\n\n- Noe annet."}"#;
        assert_eq!(
            les(json),
            Some(Release {
                versjon: "0.16.0".into(),
                notater: vec!["Cmd+K starter en Claude.".into(), "Varsel om ny versjon.".into(), "Noe annet.".into()],
            })
        );
    }

    #[test]
    fn en_tag_som_ikke_er_en_versjon_gir_ingen_release() {
        assert_eq!(les(r#"{"tag_name":"nightly","body":""}"#), None);
        assert_eq!(les(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn nyere_sammenligner_tall_og_ikke_tekst() {
        assert!(nyere("0.16.0", "0.15.2"));
        assert!(nyere("0.15.10", "0.15.9"));
        assert!(!nyere("0.15.2", "0.15.2"));
        assert!(!nyere("0.15.1", "0.15.2"));
        assert!(!nyere("rart", "0.15.2"));
    }
}
