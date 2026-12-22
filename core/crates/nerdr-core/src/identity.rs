//! The core's id and the name people see. The name is kept in the state directory, so
//! `list` finds it also for a core that does not run.

use nerdr_core_protocol::identity::{CoreInfo, CoreRenameParams};
use nerdr_core_protocol::{ErrorKind, RpcError};
use std::fs;
use std::path::{Path, PathBuf};

pub const NAME_FILE: &str = "name";
const MAX_NAME_CHARS: usize = 64;

pub struct Identity {
    id: String,
    /// None in tests that run a hub without a state directory.
    state: Option<PathBuf>,
    name: Option<String>,
}

impl Identity {
    pub fn load(id: String, state: Option<PathBuf>) -> Identity {
        let name = state.as_deref().and_then(read_name);
        Identity { id, state, name }
    }

    pub fn info(&self) -> CoreInfo {
        CoreInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    pub fn rename(&mut self, params: CoreRenameParams) -> Result<CoreInfo, RpcError> {
        let name = check_name(&params.name)?;
        if let Some(state) = &self.state {
            write_name(state, &name).map_err(|e| {
                RpcError::new(ErrorKind::Internal, format!("cannot save the name: {e}"))
            })?;
        }
        self.name = Some(name);
        Ok(self.info())
    }
}

pub fn read_name(state: &Path) -> Option<String> {
    let text = fs::read_to_string(state.join(NAME_FILE)).ok()?;
    check_name(&text).ok()
}

/// Through a file beside it, so a core that stops halfway leaves the old name.
fn write_name(state: &Path, name: &str) -> std::io::Result<()> {
    let part = state.join(format!("{NAME_FILE}.new"));
    fs::write(&part, name)?;
    fs::rename(part, state.join(NAME_FILE))
}

/// A name is shown on one line, as the sessions' names are.
fn check_name(name: &str) -> Result<String, RpcError> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().any(char::is_control)
        || name.chars().count() > MAX_NAME_CHARS
    {
        return Err(RpcError::new(
            ErrorKind::Invalid,
            format!("core name {name:?} is blank, has control characters or is longer than {MAX_NAME_CHARS} characters"),
        ));
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nerdr-identity-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_name_is_kept_for_the_next_core_and_the_id_stays() {
        let dir = folder("kept");
        let mut first = Identity::load("k7f3".into(), Some(dir.clone()));
        assert_eq!(first.info().name, None);
        let info = first
            .rename(CoreRenameParams {
                name: " fagdag ".into(),
            })
            .unwrap();
        assert_eq!(
            (info.id.as_str(), info.name.as_deref()),
            ("k7f3", Some("fagdag"))
        );
        assert_eq!(
            Identity::load("k7f3".into(), Some(dir.clone()))
                .info()
                .name
                .as_deref(),
            Some("fagdag")
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_blank_or_long_name_changes_nothing() {
        let mut core = Identity::load("k1".into(), None);
        for bad in ["  ", "to\nlinjer", &"x".repeat(65)] {
            let e = core
                .rename(CoreRenameParams { name: bad.into() })
                .unwrap_err();
            assert!(matches!(e.data.kind, ErrorKind::Invalid), "{bad:?}");
        }
        assert_eq!(core.info().name, None);
        assert!(core
            .rename(CoreRenameParams {
                name: "x".repeat(64)
            })
            .is_ok());
    }

    #[test]
    fn a_name_file_that_is_not_a_name_is_none() {
        let dir = folder("bad");
        fs::write(dir.join(NAME_FILE), "\n").unwrap();
        assert_eq!(read_name(&dir), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
