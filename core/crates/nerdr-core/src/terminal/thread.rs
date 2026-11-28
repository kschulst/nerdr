use super::pty::Reaper;
use super::vt::Vt;
use super::{Command, Event};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

const READ_CHUNK: usize = 64 * 1024;
const MAX_DRAIN_CHUNKS: usize = 64;
const KILL_AFTER: Duration = Duration::from_secs(2);

struct Terminal {
    master: Option<OwnedFd>,
    vt: Vt,
    out: Vec<u8>,
    exited: bool,
}

enum Read {
    Data,
    Blocked,
    Closed,
}

pub fn run(
    master: OwnedFd,
    vt: Vt,
    commands: Receiver<Command>,
    wake: OwnedFd,
    reaper: Reaper,
    mut notify: impl FnMut(Event),
) {
    let mut t = Terminal {
        master: Some(master),
        vt,
        out: Vec::new(),
        exited: false,
    };
    let mut stopping = false;
    let mut kill_at: Option<Instant> = None;

    loop {
        loop {
            let (command, last) = match commands.try_recv() {
                Ok(command) => (command, false),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => (Command::Stop, true),
            };
            match command {
                Command::Read { lines, reply } => reply(t.vt.text(lines)),
                Command::Reaped(exit) => {
                    t.exited = true;
                    t.drain();
                    notify(Event::Exited(exit));
                }
                Command::Stop if !stopping => {
                    stopping = true;
                    if !t.exited {
                        reaper.signal_group(libc::SIGHUP);
                        kill_at = Some(Instant::now() + KILL_AFTER);
                    }
                }
                Command::Stop => {}
            }
            if last {
                break;
            }
        }
        if stopping && t.exited {
            break;
        }
        if kill_at.is_some_and(|at| Instant::now() >= at) {
            reaper.signal_group(libc::SIGKILL);
            kill_at = None;
        }

        t.write_out();
        let timeout = kill_at.map_or(-1, |at| {
            at.saturating_duration_since(Instant::now()).as_millis() as i32 + 1
        });
        let mut fds = [
            libc::pollfd {
                fd: wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: t.master_fd(),
                events: libc::POLLIN | if t.out.is_empty() { 0 } else { libc::POLLOUT },
                revents: 0,
            },
        ];
        let n = if t.master.is_some() { 2 } else { 1 };
        unsafe { libc::poll(fds.as_mut_ptr(), n as libc::nfds_t, timeout) };

        if fds[0].revents != 0 {
            discard(wake.as_raw_fd());
        }
        if n == 2 && fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            if let Read::Closed = t.read_once() {
                t.master = None;
            }
        }
    }
    drop(t.master.take());
    notify(Event::Gone);
}

impl Terminal {
    fn master_fd(&self) -> RawFd {
        self.master.as_ref().map_or(-1, |m| m.as_raw_fd())
    }

    fn read_once(&mut self) -> Read {
        let mut buf = [0u8; READ_CHUNK];
        let n = unsafe { libc::read(self.master_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n > 0 {
            let replies = self.vt.feed(&buf[..n as usize]);
            self.out.append(replies);
            return Read::Data;
        }
        // EIO is how a closed slave looks on Linux; macOS reads 0.
        match io::Error::last_os_error().kind() {
            _ if n == 0 => Read::Closed,
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Read::Blocked,
            _ => Read::Closed,
        }
    }

    /// Takes what the program wrote before it exited, so `read` shows its last words.
    fn drain(&mut self) {
        for _ in 0..MAX_DRAIN_CHUNKS {
            if self.master.is_none() {
                return;
            }
            match self.read_once() {
                Read::Data => {}
                Read::Blocked => return,
                Read::Closed => {
                    self.master = None;
                    return;
                }
            }
        }
    }

    /// Never blocks: a program that ignores stdin must not stop the reading of its output.
    fn write_out(&mut self) {
        while !self.out.is_empty() && self.master.is_some() {
            let n =
                unsafe { libc::write(self.master_fd(), self.out.as_ptr().cast(), self.out.len()) };
            if n > 0 {
                self.out.drain(..n as usize);
            } else if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
        }
    }
}

fn discard(fd: RawFd) {
    let mut buf = [0u8; 64];
    while unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
}
