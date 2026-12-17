//! `nerdr diff`: ber nerdr-app vise diffen til en mappe eller en PR i
//! terminalen kommandoen kjører i, så kommentarene i diffen går til Claude-en
//! der.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use nerdr_kjerne::kobling::forbindelse;
use nerdr_kjerne::terminaler::{DIFF, DIFF_BEDT, DIFF_PR};
use nerdr_kjerne::{git, nå_ms, ny};
use serde_json::json;

use crate::kommandoer::{kjernefeil, skriv};

pub fn diff(kilde: Option<&str>) -> io::Result<()> {
    let terminal = env::var("NERDR_CORE_TERMINAL")
        .map_err(|_| io::Error::other("nerdr diff virker bare i en terminal i nerdr."))?;
    let her = env::current_dir()?;
    let (mappe, pr) = match kilde {
        Some(url) if url.starts_with("https://") => {
            let slug = pr_slug(url).ok_or_else(|| io::Error::other(format!("{url} er ikke en lenke til en PR på GitHub")))?;
            let mappe = klone(&slug, &her).ok_or_else(|| {
                io::Error::other(format!("fant ingen klone av {slug} her eller i {}", ny::MAPPER_VARIABEL))
            })?;
            (mappe, Some(url))
        }
        Some(mappe) => {
            (fs::canonicalize(mappe).map_err(|feil| io::Error::other(format!("fant ikke mappa {mappe}: {feil}")))?, None)
        }
        None => (her, None),
    };
    if git::les(&mappe).is_none() {
        return Err(io::Error::other(format!("{} er ikke i et git-repo", mappe.display())));
    }

    let mut c = forbindelse(false)?.ok_or_else(|| io::Error::other("fikk ikke kontakt med kjernen"))?;
    let mut set = BTreeMap::from([
        (DIFF.to_string(), mappe.display().to_string()),
        (DIFF_BEDT.to_string(), nå_ms().to_string()),
    ]);
    let mut remove = Vec::new();
    match pr {
        Some(url) => {
            set.insert(DIFF_PR.to_string(), url.to_string());
        }
        None => remove.push(DIFF_PR.to_string()),
    }
    c.request("terminal.label", json!({ "id": terminal, "set": set, "remove": remove })).map_err(kjernefeil)?;

    let hva = pr.map_or_else(|| format!("endringene i {}", mappe.display()), |url| format!("{url} fra {}", mappe.display()));
    skriv(&format!(
        "nerdr-app viser {hva} i denne terminalen. Kommentarene brukeren skriver i diffen, kommer hit som meldinger.\n"
    ))
}

/// `eier/repo` fra en lenke som `https://github.com/eier/repo/pull/12`.
fn pr_slug(url: &str) -> Option<String> {
    let mut deler = url.strip_prefix("https://github.com/")?.split(['/', '#', '?']);
    let (eier, repo) = (deler.next()?, deler.next()?);
    let nummer = (deler.next()? == "pull").then(|| deler.next())??;
    (!eier.is_empty() && !repo.is_empty() && nummer.parse::<u32>().is_ok()).then(|| format!("{eier}/{repo}"))
}

/// Repoet du står i går først, så et worktree av klonen brukes framfor klonen.
fn klone(slug: &str, her: &Path) -> Option<PathBuf> {
    let er_klonen = |rot: &Path| git::github(rot).is_some_and(|s| s.eq_ignore_ascii_case(slug));
    if let Some(repo) = git::les(her)
        && er_klonen(&repo.rot)
    {
        return Some(her.to_path_buf());
    }
    let hjem = PathBuf::from(env::var("HOME").unwrap_or_default());
    let røtter = ny::røtter(&ny::mapper(), &hjem);
    røtter.iter().find_map(|rot| {
        let barn = fs::read_dir(rot).ok()?.flatten().map(|e| e.path());
        std::iter::once(rot.clone()).chain(barn).find(|m| m.join(".git").is_dir() && er_klonen(m))
    })
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn pr_slug_tar_lenker_til_en_pr_og_dens_faner() {
        assert_eq!(pr_slug("https://github.com/eier/repo/pull/12").as_deref(), Some("eier/repo"));
        assert_eq!(pr_slug("https://github.com/eier/repo/pull/12/files#diff-1").as_deref(), Some("eier/repo"));
        assert_eq!(pr_slug("https://github.com/eier/repo/issues/12"), None);
        assert_eq!(pr_slug("https://github.com/eier/repo/pull/abc"), None);
    }
}
