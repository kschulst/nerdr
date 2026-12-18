//! The latest release on GitHub, for the notice about a new version. It is the only
//! network call nerdr makes, and only when you have turned it on.

use std::io;
use std::process::Command;

pub const REPO: &str = "nicolayro/nerdr";

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
}

/// With `curl`, which every Mac has, instead of an HTTP client among the dependencies.
pub fn latest() -> io::Result<Release> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json"])
        .arg(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    parse(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| io::Error::other("svaret fra GitHub hadde ingen versjon"))
}

fn parse(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    parts(&version)?;
    Some(Release { version, notes: notes(v["body"].as_str().unwrap_or_default()) })
}

/// The bullet points in the notes, without markdown, since the card shows plain text.
fn notes(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim().strip_prefix("- ")).map(|l| l.replace(['`', '*'], "")).collect()
}

fn parts(version: &str) -> Option<(u64, u64, u64)> {
    let mut d = version.split('.').map(|s| s.parse::<u64>().ok());
    let parts = (d.next()??, d.next()??, d.next()??);
    d.next().is_none().then_some(parts)
}

/// A version that cannot be read is never newer.
pub fn newer(version: &str, than: &str) -> bool {
    matches!((parts(version), parts(than)), (Some(a), Some(b)) if a > b)
}

/// The command that installs the latest release over the one in place.
pub fn install_command() -> String {
    format!("curl -fsSL https://github.com/{REPO}/releases/latest/download/installer.sh | sh")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_and_points_from_the_release() {
        let json = r#"{"tag_name":"v0.16.0","body":"**Nytt**\n\n- `Cmd+K` starter en Claude.\n- Varsel om ny versjon.\n\n**Rettet**\n\n- Noe annet."}"#;
        assert_eq!(
            parse(json),
            Some(Release {
                version: "0.16.0".into(),
                notes: vec!["Cmd+K starter en Claude.".into(), "Varsel om ny versjon.".into(), "Noe annet.".into()],
            })
        );
    }

    #[test]
    fn a_tag_that_is_not_a_version_gives_no_release() {
        assert_eq!(parse(r#"{"tag_name":"nightly","body":""}"#), None);
        assert_eq!(parse(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn newer_compares_numbers_and_not_text() {
        assert!(newer("0.16.0", "0.15.2"));
        assert!(newer("0.15.10", "0.15.9"));
        assert!(!newer("0.15.2", "0.15.2"));
        assert!(!newer("0.15.1", "0.15.2"));
        assert!(!newer("rart", "0.15.2"));
    }
}
