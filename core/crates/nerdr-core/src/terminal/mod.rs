pub mod display;
mod ffi;
mod foreground;
mod history;
mod input;
mod keys;
pub mod pty;
mod render;
mod stop;
mod thread;
mod tick;
pub mod vt;

use crate::screen::Frame;
use display::Display;
use nerdr_core_protocol::events::Clipboard;
use nerdr_core_protocol::input::InputEvent;
use nerdr_core_protocol::screen::ScrollbackResult;
use nerdr_core_protocol::terminal::{Exit, Process, Status};
use pty::{Group, Spawned};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;

pub use input::InputError;

pub enum Command {
    Input {
        events: Vec<InputEvent>,
        reply: Box<dyn FnOnce(Result<(), InputError>) + Send>,
    },
    Read {
        lines: Option<u32>,
        reply: Box<dyn FnOnce(String) + Send>,
    },
    Scrollback {
        from: u64,
        count: u32,
        reply: Box<dyn FnOnce(ScrollbackResult) + Send>,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    Display(Arc<Display>),
    /// Make a `Frame` per tick while someone watches, and none otherwise.
    Watch(bool),
    /// Write history and screen to the file, for the next core.
    Save(std::path::PathBuf),
    /// Give up the terminal to the next core and end the thread, with the program running.
    Handover(Sender<Piece>),
    Stop,
    Exited(Exit),
}

pub enum Event {
    Screen(Arc<Frame>),
    Exited(Exit),
    Gone,
    Bell,
    Clipboard(Clipboard, String),
    Title(String),
    Cwd(String),
    Foreground(Process),
    /// `None` is a `clear`. `after_inputs` is how many `terminal.input` calls the terminal had
    /// taken when the program reported it, so a waiter can tell a status from before an input
    /// from one after it.
    Status {
        status: Option<Status>,
        after_inputs: u64,
    },
    /// A `terminal.input` that wrote nothing to the program, so the hub takes it back out of
    /// its count.
    InputUnwritten,
}

impl Event {
    /// A kind that is only about the newest value is sent once per read. One a client must see
    /// every occurrence of returns true here.
    fn keeps_every_occurrence(&self) -> bool {
        matches!(
            self,
            Event::Screen(_)
                | Event::Exited(_)
                | Event::Gone
                | Event::Status { .. }
                | Event::Clipboard(..)
                | Event::InputUnwritten
        )
    }
}

/// A flood of one kind from a single read becomes one event, at the place of the newest.
fn coalesce(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for event in events {
        if !event.keeps_every_occurrence() {
            out.retain(|o| std::mem::discriminant(o) != std::mem::discriminant(&event));
        }
        out.push(event);
    }
    out
}

/// What a terminal gives the next core.
pub struct Piece {
    /// None once the program closed its side.
    pub master: Option<OwnedFd>,
    pub screen: Vec<u8>,
    /// Replies to the program it has not read yet.
    pub unwritten: Vec<u8>,
}

/// What the hub holds. Only data crosses it, so it can become a process boundary.
#[derive(Clone)]
pub struct Handle {
    tx: Sender<Command>,
    wake: Arc<OwnedFd>,
}

impl Handle {
    pub fn send(&self, command: Command) {
        if self.tx.send(command).is_ok() {
            unsafe { libc::write(self.wake.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        }
    }
}

pub fn start(
    id: &str,
    spawned: Spawned,
    cols: u16,
    rows: u16,
    display: &Display,
    replay: Option<Vec<u8>>,
    notify: impl FnMut(Event) + Send + 'static,
) -> Handle {
    let thread = Thread {
        master: Some(spawned.master),
        pid: spawned.pid,
        screen: Screen::Replay(replay),
        unwritten: Vec::new(),
    };
    launch(id, thread, cols, rows, display, notify)
}

/// A terminal a core before this one started, in this process. The program is still a child
/// of it, unreaped if it exited, so the pid and its group are still the program's.
pub fn adopt(
    id: &str,
    piece: Piece,
    pid: i32,
    cols: u16,
    rows: u16,
    display: &Display,
    notify: impl FnMut(Event) + Send + 'static,
) -> Handle {
    let thread = Thread {
        master: piece.master,
        pid,
        screen: Screen::Continued(piece.screen),
        unwritten: piece.unwritten,
    };
    launch(id, thread, cols, rows, display, notify)
}

struct Thread {
    master: Option<OwnedFd>,
    pid: i32,
    screen: Screen,
    unwritten: Vec<u8>,
}

/// Bytes and not a `Vt`, which cannot move to the thread.
enum Screen {
    /// What the terminal of an ended program showed, above the new program's output.
    Replay(Option<Vec<u8>>),
    /// The same program's screen with its modes, from the core before.
    Continued(Vec<u8>),
}

impl Screen {
    fn into_vt(self, cols: u16, rows: u16, display: &Display) -> vt::Vt {
        let vt = vt::Vt::new(cols, rows, display);
        match self {
            Screen::Replay(replay) => replayed(vt, replay),
            Screen::Continued(bytes) => continued(vt, &bytes),
        }
    }
}

fn launch(
    id: &str,
    t: Thread,
    cols: u16,
    rows: u16,
    display: &Display,
    notify: impl FnMut(Event) + Send + 'static,
) -> Handle {
    let mut ends = [0; 2];
    assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0, "pipe");
    let (wake_rx, wake_tx) =
        unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    for fd in ends {
        unsafe {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            let flags = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    let (tx, rx) = mpsc::channel();
    let handle = Handle {
        tx,
        wake: Arc::new(wake_tx),
    };

    let for_watcher = handle.clone();
    pty::watch_exit(t.pid, move |exit| for_watcher.send(Command::Exited(exit)));
    let group = Group::new(t.pid);
    let display = display.clone();
    std::thread::Builder::new()
        .name(format!("terminal-{id}"))
        .spawn(move || {
            thread::run(
                t.master,
                t.screen.into_vt(cols, rows, &display),
                t.unwritten,
                (cols, rows, display.cell_px),
                rx,
                wake_rx,
                group,
                notify,
            )
        })
        .expect("spawn terminal thread");
    handle
}

/// Before the program's output, which then starts on a line of its own below it.
fn replayed(mut vt: vt::Vt, replay: Option<Vec<u8>>) -> vt::Vt {
    if let Some(bytes) = replay {
        vt.feed(&bytes).clear();
        vt.feed(b"\x1b[0m\r\n").clear();
        vt.take_events();
    }
    vt
}

/// The answers were for questions the program asked the core before.
fn continued(mut vt: vt::Vt, bytes: &[u8]) -> vt::Vt {
    vt.feed(bytes).clear();
    vt.take_events();
    vt
}

#[cfg(test)]
mod tests;
