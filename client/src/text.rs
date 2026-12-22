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

/// The session name when someone gave it, with `nerdr ny --navn` or «gi nytt navn». It goes
/// before the title Claude Code sets. The name the core gives from the folder a session
/// started in, is no name, since the Claude can be in another folder by now.
pub fn own_name(terminal: &Terminal) -> Option<&str> {
    let name = terminal.session_name.as_str();
    (terminal.labels.named && !name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_name_is_only_a_name_someone_gave() {
        let t = |name: &str, named: bool| Terminal {
            session_name: name.into(),
            labels: crate::terminal::Labels { named, ..Default::default() },
            ..crate::terminal::sample("t1")
        };
        assert_eq!(own_name(&t("bruker", false)), None, "the folder the shell started in");
        assert_eq!(own_name(&t("Fiks reconnect", true)), Some("Fiks reconnect"));
        assert_eq!(own_name(&t("nerdr", true)), Some("nerdr"));
        assert_eq!(own_name(&t("", true)), None);
    }

    #[test]
    fn folder_name_is_the_last_part_of_the_path() {
        assert_eq!(folder_name(Path::new("/h/git/nerdr")), "nerdr");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
