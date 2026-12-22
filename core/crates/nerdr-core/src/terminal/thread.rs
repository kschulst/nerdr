use super::foreground::Watcher;
use super::pty::{self, Group};
use super::stop::{Step, Stopping};
use super::tick::{Tick, Ticker};
use super::vt::Vt;
use super::{Command, Event, Piece};
use crate::screen::Frame;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::sync::mpsc::{Receiver, SendError, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

const READ_CHUNK: usize = 64 * 1024;
const MAX_DRAIN_CHUNKS: usize = 64;

struct Terminal {
    master: Option<OwnedFd>,
    vt: Vt,
    out: Vec<u8>,
    exited: bool,
    cols: u16,
    rows: u16,
    cell_px: (u32, u32),
    watching: bool,
    ticker: Ticker,
    watcher: Watcher,
    /// Once the program reports its own directory, the OS is not asked for it.
    reports_cwd: bool,
    /// The last frame sent, so a tick that changed nothing sends nothing.
    sent: Option<Arc<Frame>>,
}

enum Read {
    Data,
    Blocked,
    Closed,
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    master: Option<OwnedFd>,
    vt: Vt,
    unwritten: Vec<u8>,
    (cols, rows, cell_px): (u16, u16, (u32, u32)),
    commands: Receiver<Command>,
    wake: OwnedFd,
    group: Group,
    mut notify: impl FnMut(Event),
) {
    let mut t = Terminal {
        master,
        vt,
        out: unwritten,
        exited: false,
        cols,
        rows,
        cell_px,
        watching: false,
        ticker: Ticker::default(),
        watcher: Watcher::new(Instant::now()),
        reports_cwd: false,
        sent: None,
    };
    let mut stopping: Option<Stopping> = None;

    loop {
        loop {
            let (command, last) = match commands.try_recv() {
                Ok(command) => (command, false),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => (Command::Stop, true),
            };
            match command {
                Command::Read { lines, reply } => reply(t.vt.text(lines)),
                Command::Scrollback { from, count, reply } => reply(t.vt.scrollback(from, count)),
                Command::Resize { cols, rows } => t.resize(cols, rows),
                Command::Watch(on) => {
                    t.watching = on;
                    t.sent = None;
                    t.ticker.touch();
                }
                Command::Display(display) => {
                    t.cell_px = display.cell_px;
                    let replies = t.vt.set_display(&display);
                    t.out.append(replies);
                    t.set_pty_size();
                    t.ticker.touch();
                }
                Command::Input { events, reply } => {
                    let written = t.vt.effects.inputs;
                    let result = t.vt.input(&events);
                    if t.vt.effects.inputs == written {
                        notify(Event::InputUnwritten);
                    }
                    t.out.append(t.vt.feed(b""));
                    reply(result);
                }
                Command::Save(path) => crate::restore::write_screen(&path, t.vt.dump()),
                Command::Handover(to) => {
                    t.write_out();
                    let piece = Piece {
                        master: t.master.take(),
                        screen: t.vt.dump_with_state(),
                        unwritten: std::mem::take(&mut t.out),
                    };
                    match to.send(piece) {
                        // No reap and no `Gone`: the program and the terminal go on in the next core.
                        Ok(()) => return,
                        // The core gave up waiting and kept this thread, so it goes on.
                        Err(SendError(piece)) => {
                            t.master = piece.master;
                            t.out = piece.unwritten;
                        }
                    }
                }
                Command::Exited(exit) => {
                    t.exited = true;
                    t.drain();
                    t.send_events(&mut notify);
                    notify(Event::Exited(exit));
                }
                Command::Stop if stopping.is_none() => {
                    // The leader is unreaped until we are done, so this is safe after it exited too.
                    group.signal(libc::SIGHUP);
                    stopping = Some(Stopping::new(Instant::now()));
                }
                Command::Stop => {}
            }
            if last {
                break;
            }
        }
        let mut timeout = -1;
        if let Some(s) = &mut stopping {
            match s.step(Instant::now(), t.exited, group.has_live_members()) {
                Step::Done => break,
                Step::Kill => {
                    group.signal(libc::SIGKILL);
                    timeout = 0;
                }
                Step::Wait(d) => timeout = d.as_millis() as i32 + 1,
            }
        }

        t.write_out();
        t.send_events(&mut notify);
        if t.master.is_some() && !t.exited {
            t.poll_os(&mut notify);
            let wait = t.watcher.until_due(Instant::now());
            timeout = poll_timeout(timeout, wait);
        }
        if t.watching {
            match t.ticker.due(Instant::now()) {
                Tick::Now => {
                    t.send_frame(&mut notify);
                    t.ticker.made(Instant::now());
                    // An open hold touched the ticker again, and no output will wake the loop.
                    if let Tick::Wait(d) = t.ticker.due(Instant::now()) {
                        timeout = poll_timeout(timeout, d);
                    }
                }
                Tick::Wait(d) => timeout = poll_timeout(timeout, d),
                Tick::Idle => {}
            }
        }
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
    group.reap();
    drop(t.master.take());
    notify(Event::Gone);
}

impl Terminal {
    fn resize(&mut self, cols: u16, rows: u16) {
        if (cols, rows) == (self.cols, self.rows) {
            return;
        }
        (self.cols, self.rows) = (cols, rows);
        let replies = self.vt.resize(cols, rows);
        self.out.append(replies);
        self.ticker.touch();
        self.set_pty_size();
    }

    fn send_events(&mut self, notify: &mut impl FnMut(Event)) {
        for event in self.vt.take_events() {
            self.reports_cwd |= matches!(event, Event::Cwd(_));
            notify(event);
        }
    }

    fn poll_os(&mut self, notify: &mut impl FnMut(Event)) {
        let fd = self.master_fd();
        for event in self.watcher.poll(Instant::now(), fd, self.reports_cwd) {
            notify(event);
        }
    }

    fn send_frame(&mut self, notify: &mut impl FnMut(Event)) {
        let frame = self.vt.frame(Instant::now());
        if self.vt.holding() {
            self.ticker.touch();
        }
        if self.sent.as_ref().is_some_and(|s| Arc::ptr_eq(s, &frame)) {
            return;
        }
        self.sent = Some(frame.clone());
        notify(Event::Screen(frame));
    }

    fn set_pty_size(&self) {
        if let Some(master) = &self.master {
            pty::set_size(master, self.cols, self.rows, self.cell_px);
        }
    }

    fn master_fd(&self) -> RawFd {
        self.master.as_ref().map_or(-1, |m| m.as_raw_fd())
    }

    fn read_once(&mut self) -> Read {
        let mut buf = [0u8; READ_CHUNK];
        let n = unsafe { libc::read(self.master_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n > 0 {
            let replies = self.vt.feed(&buf[..n as usize]);
            self.out.append(replies);
            self.ticker.touch();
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

/// Poll's timeout is -1 for none, so the smaller of two means the smaller non-negative one.
fn poll_timeout(current: i32, wanted: std::time::Duration) -> i32 {
    let wanted = wanted.as_millis() as i32 + 1;
    if current < 0 {
        wanted
    } else {
        current.min(wanted)
    }
}

fn discard(fd: RawFd) {
    let mut buf = [0u8; 64];
    while unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
}
