//! The releases on GitHub, for the notice about a new version and what is new. It is the only
//! network call nerdr makes, and only when you have turned it on.

use std::io;
use std::process::Command;

pub const REPO: &str = "nicolayro/nerdr";

/// The newest release, and the notes of every release since the one installed, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<Notes>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    pub version: String,
    /// The heading, such as «Nytt», and its points. Points before any heading have none.
    pub sections: Vec<(String, Vec<String>)>,
}

/// The notes cover every release after `installed`, so skipping versions skips no news.
pub fn latest(installed: &str) -> io::Result<Release> {
    parse(&fetch()?, Some(installed)).ok_or_else(|| io::Error::other("svaret fra GitHub hadde ingen versjon"))
}

pub fn history() -> io::Result<Vec<Notes>> {
    parse(&fetch()?, None).map(|r| r.notes).ok_or_else(|| io::Error::other("svaret fra GitHub hadde ingen versjon"))
}

/// With `curl`, which every Mac has, instead of an HTTP client among the dependencies.
fn fetch() -> io::Result<String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "20", "-H", "Accept: application/vnd.github+json"])
        .arg(format!("https://api.github.com/repos/{REPO}/releases?per_page=30"))
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse(json: &str, installed: Option<&str>) -> Option<Release> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    let mut releases: Vec<((u64, u64, u64), &str)> = list
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false) && !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| Some((parts(r["tag_name"].as_str()?.trim_start_matches('v'))?, r["body"].as_str().unwrap_or_default())))
        .collect();
    releases.sort_by_key(|r| std::cmp::Reverse(r.0));
    let (major, minor, patch) = releases.first()?.0;
    let since = installed.and_then(parts);
    let notes = releases
        .iter()
        .take_while(|(v, _)| since.is_none_or(|s| *v > s))
        .map(|&((a, b, c), body)| Notes { version: format!("{a}.{b}.{c}"), sections: sections(body) })
        .filter(|n| !n.sections.is_empty())
        .collect();
    Some(Release { version: format!("{major}.{minor}.{patch}"), notes })
}

/// The bullet points under each bold heading, without markdown, since the app shows plain text.
fn sections(text: &str) -> Vec<(String, Vec<String>)> {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(point) = line.strip_prefix("- ") {
            if sections.is_empty() {
                sections.push((String::new(), Vec::new()));
            }
            sections.last_mut().unwrap().1.push(point.replace(['`', '*'], ""));
        } else if line.starts_with("**") {
            sections.push((line.trim_matches('*').to_string(), Vec::new()));
        }
    }
    sections.retain(|(_, points)| !points.is_empty());
    sections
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

    fn release(tag: &str, body: &str) -> serde_json::Value {
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": false, "body": body })
    }

    fn list(releases: &[serde_json::Value]) -> String {
        serde_json::to_string(releases).unwrap()
    }

    fn section(title: &str, points: &[&str]) -> (String, Vec<String>) {
        (title.into(), points.iter().map(|p| p.to_string()).collect())
    }

    #[test]
    fn the_sections_of_the_release_without_markdown() {
        let json = list(&[release("v0.16.0", "**Nytt**\n\n- `Cmd+K` starter en Claude.\n- Varsel om ny versjon.\n\n**Rettet**\n\n- Noe annet.")]);
        assert_eq!(
            parse(&json, Some("0.15.2")),
            Some(Release {
                version: "0.16.0".into(),
                notes: vec![Notes {
                    version: "0.16.0".into(),
                    sections: vec![section("Nytt", &["Cmd+K starter en Claude.", "Varsel om ny versjon."]), section("Rettet", &["Noe annet."])],
                }],
            })
        );
    }

    #[test]
    fn the_notes_of_every_release_since_the_installed_one_newest_first() {
        let json = list(&[
            release("v0.18.4", "**Nytt**\n\n- B"),
            release("v0.19.1", "**Endret**\n\n- C\n\n**Rettet**"),
            release("v0.19.0", "**Nytt**\n\n- A"),
            release("v0.18.3", "**Nytt**\n\n- Allerede installert"),
        ]);
        let found = parse(&json, Some("0.18.3")).unwrap();
        assert_eq!(found.version, "0.19.1");
        let versions: Vec<_> = found.notes.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(versions, ["0.19.1", "0.19.0", "0.18.4"]);
        assert_eq!(found.notes[0].sections, [section("Endret", &["C"])]);
    }

    #[test]
    fn the_history_has_the_installed_release_and_those_before_it() {
        let json = list(&[release("v0.19.0", "- B"), release("v0.19.1", "- C"), release("v0.18.4", "- A")]);
        let versions: Vec<_> = parse(&json, None).unwrap().notes.into_iter().map(|n| n.version).collect();
        assert_eq!(versions, ["0.19.1", "0.19.0", "0.18.4"]);
    }

    #[test]
    fn drafts_and_prereleases_are_not_the_latest() {
        let json = list(&[
            serde_json::json!({ "tag_name": "v0.20.0", "draft": true, "body": "- Utkast" }),
            serde_json::json!({ "tag_name": "v0.19.2", "prerelease": true, "body": "- Forhånd" }),
            release("v0.19.1", "- Ute"),
        ]);
        let found = parse(&json, Some("0.19.0")).unwrap();
        assert_eq!(found.version, "0.19.1");
        assert_eq!(found.notes, [Notes { version: "0.19.1".into(), sections: vec![section("", &["Ute"])] }]);
    }

    #[test]
    fn a_tag_that_is_not_a_version_gives_no_release() {
        assert_eq!(parse(&list(&[release("nightly", "")]), Some("0.15.2")), None);
        assert_eq!(parse(r#"{"message":"Not Found"}"#, Some("0.15.2")), None);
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
