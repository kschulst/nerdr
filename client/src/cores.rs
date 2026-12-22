//! The cores there are, and which of them a command means. A command says which one, as with
//! Docker; inside a terminal in nerdr the socket in the environment says it, and with one core
//! there is nothing to say.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::process::Command;

pub use nerdr_core_protocol::identity::{CoreInfo, ListedCore};
use nerdr_core_protocol::identity::{CoreListResult, CoreRenameParams};
use nerdr_core_protocol::methods::{CoreGet, CoreRename, Empty};

use crate::link::{self, Core, IfDown};

/// `all` also gives the state left by cores that never had a name.
pub fn list(all: bool) -> io::Result<Vec<ListedCore>> {
    let mut command = Command::new(link::binary());
    command.args(["list", "--json"]);
    if all {
        command.arg("--all");
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_string()));
    }
    let list: CoreListResult = serde_json::from_slice(&output.stdout).map_err(io::Error::other)?;
    Ok(list.cores)
}

/// Leaves the list, name and state. A core that runs is not forgotten, so stop it first.
pub fn forget(id: &str) -> io::Result<()> {
    let output = Command::new(link::binary()).args(["forget", id]).output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_string()));
    }
    Ok(())
}

/// Starts the core first when `start`, and is `None` when it does not run and is not started.
pub fn info(core: &Core, start: bool) -> io::Result<Option<CoreInfo>> {
    let if_down = if start { IfDown::Start } else { IfDown::Leave };
    let Some((mut c, _)) = link::connect_blocking(core, if_down).map_err(|e| io::Error::other(e.to_string()))? else {
        return Ok(None);
    };
    c.call::<CoreGet>(&Empty {}).map(Some).map_err(|e| io::Error::other(e.to_string()))
}

/// The core is started if it does not run, since the name is kept by the core.
pub fn rename(core: &Core, name: &str) -> io::Result<CoreInfo> {
    let (mut c, _) = link::connect_blocking(core, IfDown::Start)
        .map_err(|e| io::Error::other(e.to_string()))?
        .ok_or_else(|| io::Error::other("the core did not start"))?;
    c.call::<CoreRename>(&CoreRenameParams { name: name.to_string() }).map_err(|e| io::Error::other(e.to_string()))
}

/// How long a stopped core gets to save its list before its state is removed anyway.
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Stops it with its terminals and forgets it, so it is not in the list and not started again.
pub fn remove(core: &Core) -> io::Result<()> {
    link::stop(core)?;
    // The core removes the socket after it has saved its list, so the state is not written
    // again after it is gone.
    let until = std::time::Instant::now() + EXIT_WAIT;
    while core.socket().exists() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    forget(&core.id())
}

#[derive(Debug)]
pub enum ChooseError {
    /// No core has this id or name.
    NotFound(String),
    /// More than one core has this name.
    SameName(String, Vec<ListedCore>),
    /// Several cores, and nothing that says which.
    Several(Vec<ListedCore>),
    Io(io::Error),
}

impl std::fmt::Display for ChooseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChooseError::NotFound(wanted) => write!(f, "no core is called {wanted}"),
            ChooseError::SameName(name, _) => write!(f, "more than one core is called {name}, so give the id"),
            ChooseError::Several(_) => write!(f, "there are several cores, so say which"),
            ChooseError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ChooseError {}

impl From<io::Error> for ChooseError {
    fn from(e: io::Error) -> ChooseError {
        ChooseError::Io(e)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Pick {
    Id(String),
    FromEnv,
}

/// `wanted` is an id or a name, and goes first.
pub fn choose(wanted: Option<&str>) -> Result<Core, ChooseError> {
    let in_nerdr = std::env::var_os("NERDR_CORE_SOCKET").is_some_and(|s| !s.is_empty());
    if wanted.is_none() && in_nerdr {
        return Ok(Core::from_env()?);
    }
    match pick(wanted, &list(false)?)? {
        Pick::Id(id) => Ok(Core::named(&id)?),
        Pick::FromEnv => Ok(Core::from_env()?),
    }
}

fn pick(wanted: Option<&str>, cores: &[ListedCore]) -> Result<Pick, ChooseError> {
    if let Some(wanted) = wanted {
        if let Some(c) = cores.iter().find(|c| c.id == wanted) {
            return Ok(Pick::Id(c.id.clone()));
        }
        let named: Vec<&ListedCore> = cores.iter().filter(|c| c.name.as_deref() == Some(wanted)).collect();
        return match named.as_slice() {
            [one] => Ok(Pick::Id(one.id.clone())),
            [] => Err(ChooseError::NotFound(wanted.to_string())),
            _ => Err(ChooseError::SameName(wanted.to_string(), named.into_iter().cloned().collect())),
        };
    }
    // A core without a name is one started for a test, and is reached only by its id.
    let named: Vec<&ListedCore> = cores.iter().filter(|c| c.name.is_some()).collect();
    match named.as_slice() {
        [one] => Ok(Pick::Id(one.id.clone())),
        // The one in the environment, `default` outside nerdr, as before there were several.
        [] => Ok(Pick::FromEnv),
        several => Err(ChooseError::Several(several.iter().map(|c| (*c).clone()).collect())),
    }
}

/// Short, since it is in the socket path, and not from the name, since the name changes.
pub fn new_id(taken: &[ListedCore]) -> String {
    loop {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        let id = format!("k{:04x}", hasher.finish() & 0xffff);
        if !taken.iter().any(|c| c.id == id) {
            return id;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(id: &str, name: Option<&str>) -> ListedCore {
        ListedCore { id: id.into(), name: name.map(String::from), running: true, version: None, terminals: None }
    }

    #[test]
    fn what_you_ask_for_is_an_id_or_a_name() {
        let cores = [core("default", Some("main")), core("k7f3", Some("fagdag"))];
        assert_eq!(pick(Some("k7f3"), &cores).unwrap(), Pick::Id("k7f3".into()));
        assert_eq!(pick(Some("fagdag"), &cores).unwrap(), Pick::Id("k7f3".into()));
        assert!(matches!(pick(Some("jobb"), &cores), Err(ChooseError::NotFound(_))));
    }

    #[test]
    fn a_name_two_cores_have_needs_the_id() {
        let cores = [core("k1", Some("fagdag")), core("k2", Some("fagdag"))];
        assert!(matches!(pick(Some("fagdag"), &cores), Err(ChooseError::SameName(_, c)) if c.len() == 2));
    }

    #[test]
    fn without_asking_it_is_the_only_named_one_or_the_one_in_the_environment() {
        let two = [core("default", Some("main")), core("k7f3", Some("fagdag"))];
        assert!(matches!(pick(None, &two), Err(ChooseError::Several(c)) if c.len() == 2));
        assert_eq!(pick(None, &two[1..]).unwrap(), Pick::Id("k7f3".into()));
        assert_eq!(pick(None, &[]).unwrap(), Pick::FromEnv);
    }

    #[test]
    fn a_core_started_for_a_test_does_not_count_unless_asked_for() {
        let cores = [core("default", None), core("probe1", None), core("arbeid", None)];
        assert_eq!(pick(None, &cores).unwrap(), Pick::FromEnv);
        assert_eq!(pick(Some("probe1"), &cores).unwrap(), Pick::Id("probe1".into()));
        let with_named = [core("default", None), core("k7f3", Some("fagdag"))];
        assert_eq!(pick(None, &with_named).unwrap(), Pick::Id("k7f3".into()));
    }

    #[test]
    fn a_new_id_is_short_and_not_taken() {
        let id = new_id(&[]);
        assert!(id.starts_with('k') && id.len() == 5, "{id}");
        assert!(nerdr_core_protocol::paths::is_session(&id));
    }
}
