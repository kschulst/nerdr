//! `nerdr-core list`: the cores beside this one, also those that do not run. A core is one
//! that runs or has a name, so the state left by cores started for a test stays out.

use crate::{dirs, identity};
use nerdr_core_protocol::identity::{CoreListResult, ListedCore};
use nerdr_core_protocol::methods::{Empty, TerminalList};
use nerdr_core_protocol::{paths, Connection};
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

const ASK_TIMEOUT: Duration = Duration::from_secs(2);

/// A state directory, and what the core there says when it runs.
pub struct Found {
    pub id: String,
    pub name: Option<String>,
    /// Version and number of terminals.
    pub running: Option<(String, usize)>,
}

pub fn select(found: Vec<Found>, all: bool) -> Vec<ListedCore> {
    let mut cores: Vec<ListedCore> = found
        .into_iter()
        .filter(|f| all || f.running.is_some() || f.name.is_some())
        .map(|f| ListedCore {
            id: f.id,
            name: f.name,
            running: f.running.is_some(),
            version: f.running.as_ref().map(|(v, _)| v.clone()),
            terminals: f.running.map(|(_, n)| n),
        })
        .collect();
    cores.sort_by(|a, b| a.id.cmp(&b.id));
    cores
}

pub fn cores(all: bool) -> Result<CoreListResult, String> {
    let env = |k: &str| std::env::var_os(k);
    let one = dirs::state_dir(&env, "x")?;
    let base = one.parent().ok_or("the state directory has no parent")?;
    let socket = paths::socket_path().map_err(|e| e.to_string())?;
    let entries = match fs::read_dir(base) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CoreListResult { cores: Vec::new() })
        }
        Err(e) => return Err(format!("cannot read {}: {e}", base.display())),
    };
    let found = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let id = e
                .file_name()
                .to_str()
                .filter(|id| paths::is_session(id))?
                .to_string();
            let running = ask(&socket.with_file_name(format!("{id}.sock")));
            Some(Found {
                name: identity::read_name(&e.path()),
                id,
                running,
            })
        })
        .collect();
    Ok(CoreListResult {
        cores: select(found, all),
    })
}

/// Removes the state of a core that does not run, name and all, so it leaves the list.
pub fn forget(id: &str) -> Result<(), String> {
    if !paths::is_session(id) {
        return Err(format!("{id:?} is not a core id"));
    }
    let env = |k: &str| std::env::var_os(k);
    let state = dirs::state_dir(&env, id)?;
    let socket = paths::socket_path().map_err(|e| e.to_string())?;
    if ask(&socket.with_file_name(format!("{id}.sock"))).is_some() {
        return Err(format!("{id} is running, so stop it first"));
    }
    match fs::remove_dir_all(&state) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot remove {}: {e}", state.display())),
    }
}

fn ask(socket: &Path) -> Option<(String, usize)> {
    let stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(ASK_TIMEOUT)).ok()?;
    let mut conn = Connection::new(stream).ok()?;
    let hello = conn.hello().ok()?;
    let list = conn.call::<TerminalList>(&Empty {}).ok()?;
    Some((hello.core_version, list.terminals.len()))
}

pub fn table(list: &CoreListResult) -> String {
    let rows: Vec<[String; 5]> = list
        .cores
        .iter()
        .map(|c| {
            [
                c.id.clone(),
                c.name.clone().unwrap_or_default(),
                if c.running { "running" } else { "stopped" }.to_string(),
                c.version.clone().unwrap_or_default(),
                c.terminals.map(|n| n.to_string()).unwrap_or_default(),
            ]
        })
        .collect();
    let header = ["ID", "NAME", "STATE", "VERSION", "TERMINALS"].map(String::from);
    let mut widths = [0; 4];
    for (col, w) in widths.iter_mut().enumerate() {
        *w = std::iter::once(&header)
            .chain(&rows)
            .map(|r| r[col].chars().count())
            .max()
            .unwrap_or(0);
    }
    let mut out = String::new();
    for row in std::iter::once(&header).chain(&rows) {
        let mut line = String::new();
        for (col, w) in widths.iter().enumerate() {
            line += &format!("{:<w$}  ", row[col]);
        }
        line += &row[4];
        out += line.trim_end();
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(id: &str, name: Option<&str>, running: bool) -> Found {
        Found {
            id: id.into(),
            name: name.map(String::from),
            running: running.then(|| ("0.19.0".to_string(), 3)),
        }
    }

    #[test]
    fn a_core_is_one_that_runs_or_has_a_name() {
        let all = || {
            vec![
                found("probe1", None, false),
                found("fagdag", Some("fagdag"), false),
                found("default", None, true),
            ]
        };
        let ids = |cores: Vec<ListedCore>| cores.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(select(all(), false)), ["default", "fagdag"]);
        assert_eq!(ids(select(all(), true)), ["default", "fagdag", "probe1"]);
        let running = &select(all(), false)[0];
        assert_eq!(
            (running.version.as_deref(), running.terminals),
            (Some("0.19.0"), Some(3))
        );
    }

    #[test]
    fn the_table_has_a_row_per_core() {
        let list = CoreListResult {
            cores: select(
                vec![
                    found("default", Some("hoved"), true),
                    found("fagdag", None, false),
                ],
                true,
            ),
        };
        assert_eq!(
            table(&list),
            "ID       NAME   STATE    VERSION  TERMINALS\n\
             default  hoved  running  0.19.0   3\n\
             fagdag          stopped\n"
        );
    }
}
