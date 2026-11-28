use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn uid() -> u32 {
    // SAFETY: getuid takes no arguments and cannot fail.
    unsafe { libc::getuid() }
}

/// `XDG_STATE_HOME` first so tests can move the state without changing `HOME`,
/// which the terminals would inherit.
pub fn state_dir(env: &dyn Fn(&str) -> Option<OsString>, session: &str) -> Result<PathBuf, String> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = match get("XDG_STATE_HOME").filter(|p| p.is_absolute()) {
        Some(p) => p,
        None => get("HOME")
            .filter(|p| p.is_absolute())
            .ok_or("neither XDG_STATE_HOME nor HOME is set to an absolute path")?
            .join(".local/state"),
    };
    Ok(base.join("nerdr-core").join(session))
}

pub fn create_private_dir(path: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))
}

/// The socket is only as private as its directory, so anything but a real
/// directory of ours without group or other access is refused.
pub fn check_private_dir(path: &Path, uid: u32) -> Result<(), String> {
    let meta =
        fs::symlink_metadata(path).map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} is not a directory", path.display()));
    }
    if meta.uid() != uid {
        return Err(format!("{} is owned by another user", path.display()));
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err(format!(
            "{} is accessible to others; run chmod 700 {}",
            path.display(),
            path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn xdg_state_home_wins_over_home() {
        let got = state_dir(&env(&[("XDG_STATE_HOME", "/s"), ("HOME", "/h")]), "work");
        assert_eq!(got, Ok(PathBuf::from("/s/nerdr-core/work")));
    }

    #[test]
    fn a_relative_xdg_state_home_is_ignored() {
        let got = state_dir(&env(&[("XDG_STATE_HOME", "s"), ("HOME", "/h")]), "default");
        assert_eq!(got, Ok(PathBuf::from("/h/.local/state/nerdr-core/default")));
    }

    #[test]
    fn no_home_is_an_error() {
        assert!(state_dir(&env(&[]), "default").is_err());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(format!("/tmp/nct-dirs-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_private_directory_of_ours_is_accepted() {
        let dir = scratch("ok");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(check_private_dir(&dir, uid()), Ok(()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_open_directory_is_refused() {
        let dir = scratch("open");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_private_dir(&dir, uid()).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_symlink_to_a_private_directory_is_refused() {
        let dir = scratch("link");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let link = dir.with_extension("link");
        let _ = fs::remove_file(&link);
        symlink(&dir, &link).unwrap();
        assert!(check_private_dir(&link, uid()).is_err());
        fs::remove_file(&link).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
