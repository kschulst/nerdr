//! A core replaces itself with another binary in the same process. The masters of the
//! terminals stay open across `execve`, and the programs stay children of the process, so
//! they never notice. What lived in memory goes through a file.

use crate::dirs;
use crate::sessions::Handed;
use nerdr_core_protocol::terminal::Terminal;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::fd::RawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Raised when a field changes or goes. The old core asks the new binary before it runs it,
/// so a binary that cannot read the file is never run.
pub const FORMAT: u32 = 1;

const FILE: &str = "handover.json";
const SCREENS: &str = "handover";

#[derive(Serialize, Deserialize)]
pub struct Handover {
    pub format: u32,
    pub listener: RawFd,
    pub lock: RawFd,
    pub next_id: u64,
    pub sessions: Handed,
    pub terminals: Vec<HandedTerminal>,
}

#[derive(Serialize, Deserialize)]
pub struct HandedTerminal {
    pub number: u64,
    pub info: Terminal,
    pub master: Option<RawFd>,
    pub unwritten: Vec<u8>,
}

/// What a core keeps for the next one.
pub struct Kept {
    pub listener: RawFd,
    pub lock: RawFd,
    pub state: PathBuf,
    /// The core removes them from its own environment, and the next one starts from it.
    pub session: String,
    pub socket: PathBuf,
}

impl Handover {
    pub fn fds(&self) -> Vec<RawFd> {
        let masters = self.terminals.iter().filter_map(|t| t.master);
        [self.listener, self.lock]
            .into_iter()
            .chain(masters)
            .collect()
    }
}

pub fn can_take_over(binary: &Path) -> bool {
    Command::new(binary)
        .args(["can-take-over", &FORMAT.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Screens go in files of their own, since they can be megabytes.
pub fn write(
    state: &Path,
    handover: &Handover,
    screens: &[(String, &[u8])],
) -> io::Result<PathBuf> {
    let dir = state.join(SCREENS);
    let _ = fs::remove_dir_all(&dir);
    dirs::create_private_dir(&dir).map_err(io::Error::other)?;
    for (id, screen) in screens {
        write_private(&dir.join(format!("{id}.vt")), screen)?;
    }
    let file = state.join(FILE);
    write_private(
        &file,
        &serde_json::to_vec(handover).map_err(io::Error::other)?,
    )?;
    Ok(file)
}

/// Removes the files, so a core started later finds nothing to take over.
pub fn read(file: &Path) -> Result<(Handover, Vec<Vec<u8>>), String> {
    let bytes = fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let _ = fs::remove_file(file);
    let handover: Handover = serde_json::from_slice(&bytes)
        .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    if handover.format != FORMAT {
        return Err(format!(
            "handover format {} is not {FORMAT}",
            handover.format
        ));
    }
    let dir = file.with_file_name(SCREENS);
    let screens = handover
        .terminals
        .iter()
        .map(|t| fs::read(dir.join(format!("{}.vt", t.info.id))).unwrap_or_default())
        .collect();
    let _ = fs::remove_dir_all(dir);
    Ok((handover, screens))
}

pub fn remove(state: &Path) {
    let _ = fs::remove_file(state.join(FILE));
    let _ = fs::remove_dir_all(state.join(SCREENS));
}

pub fn set_cloexec(fd: RawFd, on: bool) {
    // SAFETY: fcntl on a descriptor; a closed one only gives EBADF.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        let flags = if on {
            flags | libc::FD_CLOEXEC
        } else {
            flags & !libc::FD_CLOEXEC
        };
        libc::fcntl(fd, libc::F_SETFD, flags);
    }
}

/// Only returns when the exec failed.
pub fn exec(binary: &Path, file: &Path, kept: &Kept) -> io::Error {
    Command::new(binary)
        .env("NERDR_CORE_SESSION", &kept.session)
        .env("NERDR_CORE_SOCKET", &kept.socket)
        .arg("server")
        .arg("--take-over")
        .arg(file)
        .exec()
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?
        .write_all(bytes)
}
