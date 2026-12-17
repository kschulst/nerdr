//! `nerdr diff`: ber nerdr-app vise diffen til en mappe eller en PR i
//! terminalen kommandoen kjører i, så kommentarene i diffen går til Claude-en
//! der.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use nerdr_client::id::TerminalId;
use nerdr_client::link::IfDown;
use nerdr_client::repo::Repo;
use nerdr_client::search::{ROOTS_VARIABLE, Roots};
use nerdr_client::terminal::ask_diff;
use nerdr_client::time::Timestamp;
use serde_json::json;

use crate::kommandoer::{kjernefeil, koble, skriv};

pub fn diff(kilde: Option<&str>) -> io::Result<()> {
    let terminal = env::var("NERDR_CORE_TERMINAL")
        .map_err(|_| io::Error::other("nerdr diff virker bare i en terminal i nerdr."))?;
    let her = env::current_dir()?;
    let (mappe, pr) = match kilde {
        Some(url) if url.starts_with("https://") => {
            let slug = pr_slug(url).ok_or_else(|| io::Error::other(format!("{url} er ikke en lenke til en PR på GitHub")))?;
            let mappe = klone(&slug, &her).ok_or_else(|| {
                io::Error::other(format!("fant ingen klone av {slug} her eller i {}", ROOTS_VARIABLE))
            })?;
            (mappe, Some(url))
        }
        Some(mappe) => {
            (fs::canonicalize(mappe).map_err(|feil| io::Error::other(format!("fant ikke mappa {mappe}: {feil}")))?, None)
        }
        None => (her, None),
    };
    if Repo::read(&mappe).is_none() {
        return Err(io::Error::other(format!("{} er ikke i et git-repo", mappe.display())));
    }

    let mut c = koble(IfDown::Leave)?.ok_or_else(|| io::Error::other("fikk ikke kontakt med kjernen"))?;
    let etikett = ask_diff(&TerminalId::from(terminal), &mappe, pr, Timestamp::now());
    c.request("terminal.label", json!(etikett)).map_err(kjernefeil)?;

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
    let er_klonen = |rot: &Path| Repo::read(rot).and_then(|r| r.github()).is_some_and(|s| s.eq_ignore_ascii_case(slug));
    if let Some(repo) = Repo::read(her)
        && er_klonen(&repo.root)
    {
        return Some(her.to_path_buf());
    }
    Roots::from_env().as_slice().iter().find_map(|rot| {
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
