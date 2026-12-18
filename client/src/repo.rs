//! The repo and branch a folder is in, read from `.git` without starting git.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    /// A worktree gets the name of the repo it was made from, not its own folder,
    /// which `claude -w` puts under `.claude/worktrees`.
    pub name: String,
    /// The branch, or the first seven characters of the commit when HEAD does
    /// not point at one.
    pub branch: Option<String>,
    /// The folder of the repo. A worktree gets the folder of the repo it was made from.
    pub root: PathBuf,
}

impl Repo {
    pub fn read(folder: &Path) -> Option<Repo> {
        read(folder)
    }

    /// `owner/repo` on GitHub for `origin`.
    pub fn github(&self) -> Option<String> {
        github(&self.root)
    }
}

fn read(folder: &Path) -> Option<Repo> {
    let dot_git = folder.ancestors().map(|m| m.join(".git")).find(|g| g.exists())?;
    // In a worktree `.git` is a file that points to the worktree's own git folder,
    // `<repo>/.git/worktrees/<name>`.
    let (git, common) = if dot_git.is_file() {
        let pointer = fs::read_to_string(&dot_git).ok()?;
        let path = PathBuf::from(pointer.strip_prefix("gitdir:")?.trim());
        let git = fs::canonicalize(dot_git.parent()?.join(path)).ok()?;
        let common = match git.parent() {
            Some(p) if p.file_name()? == "worktrees" => p.parent()?.to_path_buf(),
            // A submodule, with the git folder under `.git/modules`.
            _ => git.clone(),
        };
        (git, common)
    } else {
        (dot_git.clone(), dot_git.clone())
    };
    let root = match common.file_name()? {
        n if n == ".git" => common.parent()?.to_path_buf(),
        // A bare repo or a submodule has no folder above the git folder.
        _ => dot_git.parent()?.to_path_buf(),
    };
    let name = match common.file_name()? {
        n if n == ".git" => common.parent()?.file_name()?,
        // A bare repo, like `nerdr.git`.
        n => n,
    };
    let name = name.to_string_lossy();
    Some(Repo { name: name.strip_suffix(".git").unwrap_or(&name).to_string(), branch: branch(&git), root })
}

fn github(root: &Path) -> Option<String> {
    let config = fs::read_to_string(root.join(".git/config")).ok()?;
    let mut in_origin = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_origin = line == r#"[remote "origin"]"#;
        } else if in_origin && let Some(url) = line.strip_prefix("url").map(str::trim_start).and_then(|l| l.strip_prefix('=')) {
            return github_slug(url.trim());
        }
    }
    None
}

/// From `git@github.com:owner/repo.git`, `https://github.com/owner/repo` and
/// `ssh://git@github.com/owner/repo`.
pub fn github_slug(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("github.com")?;
    let rest = rest.strip_prefix([':', '/'])?.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let (owner, repo) = rest.split_once('/')?;
    (!owner.is_empty() && !repo.is_empty() && !repo.contains('/')).then(|| format!("{owner}/{repo}"))
}

fn branch(git: &Path) -> Option<String> {
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => Some(branch.to_string()),
        None => head.get(..7).map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_slug_from_ssh_https_and_ssh_url() {
        for url in ["git@github.com:owner/repo.git", "https://github.com/owner/repo", "ssh://git@github.com/owner/repo.git/"] {
            assert_eq!(github_slug(url).as_deref(), Some("owner/repo"), "{url}");
        }
        assert_eq!(github_slug("git@gitlab.com:owner/repo.git"), None);
        assert_eq!(github_slug("https://github.com/owner"), None);
    }

    #[test]
    fn github_reads_origin_and_not_other_remotes() {
        let dir = std::env::temp_dir().join(format!("nerdr-github-{}", std::process::id()));
        fs::create_dir_all(dir.join(".git")).unwrap();
        let config = "[core]\n\tbare = false\n[remote \"fork\"]\n\turl = git@github.com:meg/repo.git\n[remote \"origin\"]\n\turl = git@github.com:owner/repo.git\n";
        fs::write(dir.join(".git/config"), config).unwrap();
        assert_eq!(github(&dir).as_deref(), Some("owner/repo"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_repo_and_branch_in_repo_worktree_and_detached_head() {
        let dir = std::env::temp_dir().join(format!("nerdr-git-{}", std::process::id()));
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join(".git/worktrees/wt")).unwrap();
        fs::create_dir_all(repo.join("app/src")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(repo.join(".git/worktrees/wt/HEAD"), "0123456789abcdef\n").unwrap();
        fs::create_dir_all(dir.join("wt")).unwrap();
        let pointer = format!("gitdir: {}\n", repo.join(".git/worktrees/wt").display());
        fs::write(dir.join("wt/.git"), pointer).unwrap();
        // A relative pointer, as with worktree.useRelativePaths.
        fs::create_dir_all(repo.join(".git/worktrees/rel")).unwrap();
        fs::write(repo.join(".git/worktrees/rel/HEAD"), "ref: refs/heads/fiks\n").unwrap();
        fs::create_dir_all(repo.join(".claude/worktrees/rel")).unwrap();
        fs::write(repo.join(".claude/worktrees/rel/.git"), "gitdir: ../../../.git/worktrees/rel\n").unwrap();

        let repo_and_branch = |m: &Path| read(m).map(|r| (r.name, r.branch.unwrap_or_default()));
        assert_eq!(repo_and_branch(&repo.join("app/src")), Some(("repo".into(), "main".into())));
        assert_eq!(repo_and_branch(&dir.join("wt")), Some(("repo".into(), "0123456".into())));
        assert_eq!(repo_and_branch(&repo.join(".claude/worktrees/rel")), Some(("repo".into(), "fiks".into())));
        let root_of = |m: &Path| read(m).and_then(|r| fs::canonicalize(r.root).ok());
        let real = fs::canonicalize(&repo).ok();
        assert_eq!((root_of(&repo.join("app/src")), root_of(&dir.join("wt"))), (real.clone(), real));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn repo_in_a_folder_named_worktrees() {
        let dir = std::env::temp_dir().join(format!("nerdr-wt-{}", std::process::id()));
        fs::create_dir_all(dir.join("worktrees/.git")).unwrap();
        fs::write(dir.join("worktrees/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(read(&dir.join("worktrees")).map(|r| r.name).as_deref(), Some("worktrees"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bare_repo_without_suffix() {
        let dir = std::env::temp_dir().join(format!("nerdr-bart-{}", std::process::id()));
        fs::create_dir_all(dir.join("nerdr.git/worktrees/wt")).unwrap();
        fs::write(dir.join("nerdr.git/worktrees/wt/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::create_dir_all(dir.join("wt")).unwrap();
        fs::write(dir.join("wt/.git"), format!("gitdir: {}\n", dir.join("nerdr.git/worktrees/wt").display())).unwrap();
        assert_eq!(read(&dir.join("wt")).map(|r| r.name).as_deref(), Some("nerdr"));
        fs::remove_dir_all(dir).unwrap();
    }
}
