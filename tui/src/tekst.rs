//! Tekst som vises likt i lista, i mappevelgeren og fra kommandoene.

use std::path::Path;

use nerdr_kjerne::git::Repo;
use nerdr_kjerne::terminaler::Terminal;

pub use nerdr_kjerne::tekst::{mappenavn, med_tilde, varighet};

/// Hvor en Claude jobber: repoet, mappa utenfor git, eller sesjonen når mappa
/// er ukjent.
pub fn sted(pane: &Terminal, mappe: Option<&Path>, repo: Option<&Repo>) -> String {
    match (repo, mappe) {
        (Some(repo), _) => repo.navn.clone(),
        (None, Some(mappe)) => mappenavn(mappe),
        (None, None) => pane.sesjonsnavn.clone(),
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn varighet_i_minutter_timer_og_døgn() {
        assert_eq!(varighet(59_000), "<1m");
        assert_eq!(varighet(14 * 60_000), "14m");
        assert_eq!(varighet(3 * 3_600_000 + 60_000), "3t");
        assert_eq!(varighet(2 * 86_400_000), "2d");
    }

    #[test]
    fn mappenavn_er_siste_del_av_stien() {
        assert_eq!(mappenavn(Path::new("/h/git/nerdr")), "nerdr");
        assert_eq!(mappenavn(Path::new("/")), "/");
    }
}
