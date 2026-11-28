pub mod pty;
mod thread;
pub mod vt;

use nerdr_core_protocol::terminal::Exit;
use pty::{Reaper, Spawned};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;

pub enum Command {
    Read {
        lines: Option<u32>,
        reply: Box<dyn FnOnce(String) + Send>,
    },
    Stop,
    Reaped(Exit),
}

pub enum Event {
    Exited(Exit),
    /// The thread is done and the terminal can be removed.
    Gone,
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

    let for_reaper = handle.clone();
    let reaper = Reaper::start(spawned.pid, move |exit| {
        for_reaper.send(Command::Reaped(exit))
    });
    std::thread::Builder::new()
        .name(format!("terminal-{id}"))
        .spawn(move || {
            thread::run(
                spawned.master,
                vt::Vt::new(cols, rows),
                rx,
                wake_rx,
                reaper,
                notify,
            )
        })
        .expect("spawn terminal thread");
    handle
}

#[cfg(test)]
mod tests;
