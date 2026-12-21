use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// `sun_path` on macOS holds 104 bytes including the terminating NUL. The limit
/// applies everywhere so a path never works on one machine and fails on another.
const MAX_SOCKET_PATH_BYTES: usize = 103;

#[derive(Debug, PartialEq, Eq)]
pub enum PathError {
    TooLong(PathBuf),
    BadSession(String),
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PathError::TooLong(p) => write!(
                f,
                "socket path {} is longer than {MAX_SOCKET_PATH_BYTES} bytes; set NERDR_CORE_SOCKET to a shorter one",
                p.display()
            ),
            PathError::BadSession(s) => {
                write!(f, "bad session name {s:?}: use letters, digits, '_', '-' and '.', not starting with '.'")
            }
        }
    }
}

impl std::error::Error for PathError {}

extern "C" {
    fn getuid() -> u32;
}

pub fn socket_path() -> Result<PathBuf, PathError> {
    // SAFETY: getuid takes no arguments and cannot fail.
    resolve(&|k| std::env::var_os(k), unsafe { getuid() })
}

/// Validated here so the state directory and the socket never disagree about
/// which names are allowed.
pub fn session() -> Result<String, PathError> {
    session_from(&|k| std::env::var_os(k))
}

/// Also what `list` takes as a core among the state directories.
pub fn is_session(name: &str) -> bool {
    !name.starts_with('.')
        && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
}

fn session_from(env: &dyn Fn(&str) -> Option<OsString>) -> Result<String, PathError> {
    let session = match env("NERDR_CORE_SESSION").filter(|v| !v.is_empty()) {
        Some(s) => s.to_string_lossy().into_owned(),
        None => "default".to_string(),
    };
    if is_session(&session) {
        Ok(session)
    } else {
        Err(PathError::BadSession(session))
    }
}

fn resolve(env: &dyn Fn(&str) -> Option<OsString>, uid: u32) -> Result<PathBuf, PathError> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty());
    let session = session_from(env)?;
    let file = format!("{session}.sock");
    let path = if let Some(p) = get("NERDR_CORE_SOCKET") {
        PathBuf::from(p)
    } else if let Some(xdg) = get("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        xdg.join("nerdr-core").join(file)
    } else {
        PathBuf::from(format!("/tmp/nerdr-core-{uid}")).join(file)
    };
    if path.as_os_str().as_bytes().len() > MAX_SOCKET_PATH_BYTES {
        return Err(PathError::TooLong(path));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(vars: &[(&str, &str)]) -> Result<PathBuf, PathError> {
        let env = |k: &str| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        };
        resolve(&env, 501)
    }

    #[test]
    fn explicit_socket_wins_over_xdg() {
        let got = path(&[
            ("NERDR_CORE_SOCKET", "/tmp/x.sock"),
            ("XDG_RUNTIME_DIR", "/run/u"),
        ]);
        assert_eq!(got, Ok(PathBuf::from("/tmp/x.sock")));
    }

    #[test]
    fn xdg_runtime_dir_is_used_with_session() {
        let got = path(&[
            ("XDG_RUNTIME_DIR", "/run/u"),
            ("NERDR_CORE_SESSION", "work"),
        ]);
        assert_eq!(got, Ok(PathBuf::from("/run/u/nerdr-core/work.sock")));
    }

    #[test]
    fn falls_back_to_tmp_with_uid_and_default_session() {
        assert_eq!(
            path(&[]),
            Ok(PathBuf::from("/tmp/nerdr-core-501/default.sock"))
        );
    }

    #[test]
    fn empty_and_relative_values_are_ignored() {
        let got = path(&[
            ("NERDR_CORE_SOCKET", ""),
            ("XDG_RUNTIME_DIR", "run/u"),
            ("NERDR_CORE_SESSION", ""),
        ]);
        assert_eq!(got, Ok(PathBuf::from("/tmp/nerdr-core-501/default.sock")));
    }

    #[test]
    fn limit_is_104_bytes_including_nul() {
        let with_len = |n: usize| format!("/{}", "a".repeat(n - 1));
        assert!(path(&[("NERDR_CORE_SOCKET", &with_len(103))]).is_ok());
        assert!(matches!(
            path(&[("NERDR_CORE_SOCKET", &with_len(104))]),
            Err(PathError::TooLong(_))
        ));
    }

    #[test]
    fn session_defaults_and_validates_like_the_socket_path() {
        let env = |k: &str| (k == "NERDR_CORE_SESSION").then(|| OsString::from("work"));
        assert_eq!(session_from(&env), Ok("work".to_string()));
        assert_eq!(session_from(&|_| None), Ok("default".to_string()));
        let bad = |_: &str| Some(OsString::from("a/b"));
        assert_eq!(session_from(&bad), Err(PathError::BadSession("a/b".into())));
    }

    #[test]
    fn session_cannot_leave_the_directory() {
        for bad in ["../x", "a/b", ".hidden", "a b"] {
            assert_eq!(
                path(&[("NERDR_CORE_SESSION", bad)]),
                Err(PathError::BadSession(bad.into()))
            );
        }
    }
}
