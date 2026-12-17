//! Text that is shown the same way in every client.

use std::fs;
use std::path::{Path, PathBuf};

use crate::repo::Repo;
use crate::terminal::Terminal;

/// The name of the folder, or the whole path when it has none, like `/`.
pub fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into())
}

/// The path with `~` for the home folder. A program can report the path without
/// symlinks, so the home folder is tried that way too.
pub fn with_tilde(folder: &Path) -> String {
    let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from) else {
        return folder.display().to_string();
    };
    let real = fs::canonicalize(&home).ok();
    match [Some(&home), real.as_ref()].into_iter().flatten().find_map(|h| folder.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

/// Where a Claude works: the repo, or the folder outside git.
pub fn place(terminal: &Terminal, repo: Option<&Repo>) -> String {
    repo.map_or_else(|| folder_name(&terminal.folder), |repo| repo.name.clone())
}

/// The session name when someone has given it, with `nerdr ny --navn`, «gi nytt
/// navn» or `nerdr-core rename`. It goes before the title Claude Code sets, for
/// that is set early and stays when the task changes.
pub fn own_name<'a>(terminal: &'a Terminal, repo: Option<&Repo>) -> Option<&'a str> {
    let name = terminal.session_name.as_str();
    let without_number = name
        .rsplit_once('-')
        .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .map_or(name, |(before, _)| before);
    let defaults = [folder_name(&terminal.folder), place(terminal, repo), "claude".into()];
    (!name.is_empty() && terminal.session != *name && !defaults.iter().any(|s| s == name || s == without_number))
        .then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_name_is_a_name_that_is_not_the_folder_or_the_repo() {
        let named = |name: &str| Terminal {
            session_name: name.into(),
            folder: "/h/nerdr/.claude/worktrees/fiks".into(),
            ..crate::terminal::sample("t1")
        };
        let repo = Repo { name: "nerdr".into(), branch: None, root: "/h/nerdr".into() };
        for default in ["nerdr", "nerdr-2", "fiks", "claude", "s1", ""] {
            let t = Terminal { session: "s1".into(), ..named(default) };
            assert_eq!(own_name(&t, Some(&repo)), None, "{default}");
        }
        let t = named("Fiks reconnect");
        assert_eq!(own_name(&t, Some(&repo)), Some("Fiks reconnect"));
        assert_eq!(own_name(&named("nerdr-beta"), Some(&repo)), Some("nerdr-beta"));
    }

    #[test]
    fn folder_name_is_the_last_part_of_the_path() {
        assert_eq!(folder_name(Path::new("/h/git/nerdr")), "nerdr");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
