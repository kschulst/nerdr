use super::{invalid, Entry, Terminals};
use crate::handover::{self, HandedTerminal, Handover, Kept, FORMAT};
use crate::hub::HubMsg;
use crate::log;
use crate::restore::Saver;
use crate::sessions::Sessions;
use crate::terminal::display::Display;
use crate::terminal::{self, Command, Handle, Piece};
use nerdr_core_protocol::terminal::Terminal;
use nerdr_core_protocol::{ErrorKind, RpcError};
use std::collections::{BTreeMap, HashMap};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

/// A terminal thread answers between two polls, so this is only reached by one that hangs.
const WAIT_FOR_PIECE: Duration = Duration::from_secs(5);

impl Terminals {
    /// Only returns when this core goes on, with every terminal as it was.
    pub fn hand_over(&mut self, binary: &Path, kept: &Kept) -> RpcError {
        if self.shutting_down {
            return invalid("the core is shutting down".into());
        }
        if self.entries.values().any(|e| !e.stopping.is_empty()) {
            return invalid("a terminal is stopping".into()).hint("try again when it is gone");
        }
        if !binary.is_absolute() {
            return invalid(format!("{} is not an absolute path", binary.display()));
        }
        if !handover::can_take_over(binary) {
            return invalid(format!(
                "{} cannot take over handover format {FORMAT}",
                binary.display()
            ));
        }

        let waiting: Vec<_> = self
            .entries
            .iter()
            .map(|(&number, entry)| {
                let (to, from) = channel();
                entry.handle.send(Command::Handover(to));
                (number, from)
            })
            .collect();
        let mut pieces = BTreeMap::new();
        for (number, from) in waiting {
            match from.recv_timeout(WAIT_FOR_PIECE) {
                Ok(piece) => {
                    pieces.insert(number, piece);
                }
                Err(_) => log::line(format!("terminal t{number} did not hand over")),
            }
        }
        if pieces.len() != self.entries.len() {
            self.take_back(pieces);
            return RpcError::new(ErrorKind::Internal, "a terminal did not hand over");
        }

        let handover = Handover {
            format: FORMAT,
            listener: kept.listener,
            lock: kept.lock,
            next_id: self.next_id,
            sessions: self.sessions.hand_over(),
            terminals: self
                .entries
                .iter()
                .map(|(&number, entry)| {
                    let piece = &pieces[&number];
                    HandedTerminal {
                        number,
                        info: entry.info.clone(),
                        master: piece.master.as_ref().map(AsRawFd::as_raw_fd),
                        unwritten: piece.unwritten.clone(),
                    }
                })
                .collect(),
        };
        let screens: Vec<(String, &[u8])> = self
            .entries
            .iter()
            .map(|(number, entry)| (entry.info.id.clone(), pieces[number].screen.as_slice()))
            .collect();
        let file = match handover::write(&kept.state, &handover, &screens) {
            Ok(file) => file,
            Err(e) => {
                handover::remove(&kept.state);
                self.take_back(pieces);
                return RpcError::new(
                    ErrorKind::Internal,
                    format!("cannot write the handover: {e}"),
                );
            }
        };

        let fds = handover.fds();
        for &fd in &fds {
            handover::set_cloexec(fd, false);
        }
        log::line(format!(
            "handing {} terminals over to {}",
            self.entries.len(),
            binary.display()
        ));
        let error = handover::exec(binary, &file, kept);
        log::line(format!("cannot run {}: {error}", binary.display()));
        for &fd in &fds {
            handover::set_cloexec(fd, true);
        }
        handover::remove(&kept.state);
        self.take_back(pieces);
        RpcError::new(
            ErrorKind::Internal,
            format!("cannot run {}: {error}", binary.display()),
        )
    }

    fn take_back(&mut self, pieces: BTreeMap<u64, Piece>) {
        for (number, piece) in pieces {
            if let Some(entry) = self.entries.get_mut(&number) {
                entry.handle = adopted(&self.hub, number, &entry.info, piece, &entry.display);
                entry.inputs = 0;
                entry.status_after_inputs = 0;
                if !entry.viewers.is_empty() {
                    entry.handle.send(Command::Watch(true));
                }
            }
        }
    }

    /// `screens` are in the order of `handover.terminals`.
    pub fn taken_over(
        socket: PathBuf,
        hub: Sender<HubMsg>,
        saver: Saver,
        handover: Handover,
        screens: Vec<Vec<u8>>,
    ) -> Terminals {
        let mut terminals = Terminals::new(socket, hub, saver);
        terminals.next_id = handover.next_id;
        terminals.sessions = Sessions::taken_over(handover.sessions);
        for (handed, screen) in handover.terminals.into_iter().zip(screens) {
            let HandedTerminal {
                number,
                info,
                master,
                unwritten,
            } = handed;
            if !is_child(info.pid as i32) {
                log::line(format!(
                    "{} with pid {} is not a child, left out",
                    info.id, info.pid
                ));
                terminals.sessions.remove(number);
                drop(master.and_then(|fd| own_master(fd, &info.id)));
                continue;
            }
            let master = master.and_then(|fd| own_master(fd, &info.id));
            let piece = Piece {
                master,
                screen,
                unwritten,
            };
            let display = terminals.display.clone();
            let handle = adopted(&terminals.hub, number, &info, piece, &display);
            terminals.last_size = (info.cols, info.rows);
            let ended = info.exit.is_some().then(Instant::now);
            terminals.entries.insert(
                number,
                Entry {
                    info,
                    handle,
                    stopping: Vec::new(),
                    viewers: Default::default(),
                    outlets: HashMap::new(),
                    latest: None,
                    display,
                    inputs: 0,
                    status_after_inputs: 0,
                    ended,
                },
            );
        }
        log::line(format!("took over {} terminals", terminals.entries.len()));
        terminals
    }
}

fn adopted(
    hub: &Sender<HubMsg>,
    number: u64,
    info: &Terminal,
    piece: Piece,
    display: &Display,
) -> Handle {
    let hub = hub.clone();
    terminal::adopt(
        &info.id,
        piece,
        info.pid as i32,
        info.cols,
        info.rows,
        display,
        move |event| {
            let _ = hub.send(HubMsg::Terminal { id: number, event });
        },
    )
}

/// The file names the descriptors, so only one that is a terminal is taken, and it is closed
/// for the programs this core starts.
fn own_master(fd: i32, id: &str) -> Option<OwnedFd> {
    // SAFETY: isatty only looks at the descriptor.
    if unsafe { libc::isatty(fd) } != 1 {
        log::line(format!("{id}: descriptor {fd} is not a terminal, left out"));
        return None;
    }
    handover::set_cloexec(fd, true);
    // SAFETY: the old core gave this descriptor to this process and nothing else owns it.
    Some(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// A pid that is not ours could belong to anything, and the terminal would signal it.
fn is_child(pid: i32) -> bool {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out pointer. WNOWAIT leaves an exited child unreaped.
    let r = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    r == 0
}
