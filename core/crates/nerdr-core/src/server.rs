use crate::dirs;
use crate::env;
use crate::handover::{self, Kept};
use crate::hub::{ConnId, Hub, HubMsg, Outgoing};
use crate::log;
use crate::outlet::{flush, Sent, Slots};
use crate::restore::Saver;
use nerdr_core_protocol::rpc::{JsonRpc, Outcome, Request, Response};
use nerdr_core_protocol::{paths, ErrorKind, RpcError};
use serde_json::Value;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::net::Shutdown;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

/// A client that never sends a newline must not be able to fill the memory.
const MAX_LINE_BYTES: u64 = 16 * 1024 * 1024;

/// On macOS, std creates the pipe that reports a failed exec without close-on-exec
/// atomically. A thread that spawns at the same moment leaks that pipe's write end
/// into the core, and the spawning client then waits for it forever.
fn close_inherited_fds(except: &[RawFd]) {
    for fd in (3..1024).filter(|fd| !except.contains(fd)) {
        // SAFETY: nothing is open yet that the core owns beyond stdio.
        unsafe { libc::close(fd) };
    }
}

/// SIGHUP too, so a core started by hand stops its terminals when its own terminal closes.
const STOP_SIGNALS: [i32; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

/// Blocked before any thread starts, so every thread inherits the mask and only
/// the `signals` thread receives them, through `sigwait`.
fn stop_signal_set() -> libc::sigset_t {
    // SAFETY: the set is initialised by sigemptyset before use.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in STOP_SIGNALS {
            libc::sigaddset(&mut set, signal);
        }
        set
    }
}

/// Calls `handler` for each stop signal until it returns false. Blocks the signals in the
/// calling thread first, so it must run before any other thread starts.
pub(crate) fn on_stop_signal(
    mut handler: impl FnMut(i32) -> bool + Send + 'static,
) -> Result<(), String> {
    let set = stop_signal_set();
    // SAFETY: `set` is valid.
    unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) };
    thread::Builder::new()
        .name("signals".into())
        .spawn(move || loop {
            let mut signal = 0;
            // SAFETY: `set` is valid and `signal` is a valid out pointer.
            if unsafe { libc::sigwait(&set, &mut signal) } == 0 && !handler(signal) {
                return;
            }
        })
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn lock_path(socket: &Path) -> PathBuf {
    let mut path = socket.as_os_str().to_owned();
    path.push(".lock");
    PathBuf::from(path)
}

/// `take_over` is set when a core before this one ran this binary in its own process.
pub fn run(take_over: Option<&Path>) -> Result<(), String> {
    let taken = take_over.map(handover::read).transpose()?;
    close_inherited_fds(&taken.as_ref().map(|(h, _)| h.fds()).unwrap_or_default());
    let (hub_tx, hub_rx) = channel();
    let signals = hub_tx.clone();
    on_stop_signal(move |signal| signals.send(HubMsg::Signal(signal)).is_ok())?;
    let env_lookup = |k: &str| std::env::var_os(k);
    let session = paths::session().map_err(|e| e.to_string())?;
    let socket = paths::socket_path().map_err(|e| e.to_string())?;
    let state = dirs::state_dir(&env_lookup, &session)?;

    let socket_dir = socket.parent().ok_or("the socket path has no directory")?;
    dirs::create_private_dir(socket_dir)?;
    dirs::check_private_dir(socket_dir, dirs::uid())?;
    dirs::create_private_dir(&state)?;

    let lock = match &taken {
        // SAFETY: the core before held the lock on this descriptor and gave it on.
        Some((h, _)) => unsafe { File::from_raw_fd(h.lock) },
        None => take_lock(&socket)?,
    };
    handover::set_cloexec(lock.as_raw_fd(), true);

    // The log is already where stdout and stderr go.
    if taken.is_none() {
        redirect_output_to_log(&state)?;
    }
    log::line(format!(
        "nerdr-core {} pid {} session {session}{}",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        if taken.is_some() { ", taking over" } else { "" },
    ));
    let removed = env::clean();
    if !removed.is_empty() {
        let names: Vec<_> = removed.iter().map(|n| n.to_string_lossy()).collect();
        log::line(format!("removed from the environment: {}", names.join(" ")));
    }

    let listener = match &taken {
        // SAFETY: the core before listened on this descriptor, so a client that connected
        // during the exec waits in its queue.
        Some((h, _)) => unsafe { UnixListener::from_raw_fd(h.listener) },
        None => bind(&socket)?,
    };
    handover::set_cloexec(listener.as_raw_fd(), true);
    let kept = Kept {
        listener: listener.as_raw_fd(),
        lock: lock.as_raw_fd(),
        state: state.clone(),
        session: session.clone(),
        socket: socket.clone(),
    };
    thread::Builder::new()
        .name("accept".into())
        .spawn({
            let hub_tx = hub_tx.clone();
            move || accept_loop(listener, hub_tx)
        })
        .map_err(|e| e.to_string())?;

    let identity = crate::identity::Identity::load(session.clone(), Some(state.clone()));
    let mut hub = match taken {
        Some((handover, screens)) => Hub::taken_over(
            socket.clone(),
            hub_tx,
            Saver::resume(&state),
            identity,
            handover,
            screens,
        ),
        // After the lock, so a second core cannot move the first one's list.
        None => Hub::new(socket.clone(), hub_tx, Saver::open(&state), identity),
    };
    hub.keep_for_upgrade(kept);
    loop {
        let msg = match hub.next_deadline() {
            None => hub_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(due) => hub_rx.recv_timeout(due.saturating_duration_since(Instant::now())),
        };
        match msg {
            Ok(msg) => hub.handle(msg),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        hub.expire(Instant::now());
        if hub.finished() {
            break;
        }
    }
    // Before the lock goes, so the file is never one a new core made.
    let _ = fs::remove_file(&socket);
    log::line("stopped");
    drop(lock);
    Ok(())
}

/// Before the log is rotated, so a second core cannot take the log of the first.
fn take_lock(socket: &Path) -> Result<File, String> {
    let lock =
        File::create(lock_path(socket)).map_err(|e| format!("cannot open the lock file: {e}"))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(format!("already running on {}", socket.display())),
        Err(TryLockError::Error(e)) => Err(format!("cannot lock: {e}")),
    }
}

fn bind(socket: &Path) -> Result<UnixListener, String> {
    match fs::remove_file(socket) {
        Ok(()) => log::line("removed a stale socket"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot remove {}: {e}", socket.display())),
    }
    let listener =
        UnixListener::bind(socket).map_err(|e| format!("cannot bind {}: {e}", socket.display()))?;
    log::line(format!("listening on {}", socket.display()));
    Ok(listener)
}

fn redirect_output_to_log(state: &Path) -> Result<(), String> {
    let log = state.join("core.log");
    let _ = fs::rename(&log, state.join("core.log.old"));
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .map_err(|e| format!("cannot open {}: {e}", log.display()))?;
    if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        eprintln!("logging to {}", log.display());
    }
    // SAFETY: both descriptors are valid, and dup2 replaces 1 and 2 atomically.
    unsafe {
        if libc::dup2(file.as_raw_fd(), 1) < 0 || libc::dup2(file.as_raw_fd(), 2) < 0 {
            return Err("cannot redirect output to the log".into());
        }
    }
    Ok(())
}

fn accept_loop(listener: UnixListener, hub: Sender<HubMsg>) {
    static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                log::line(format!("accept failed: {e}"));
                continue;
            }
        };
        let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
        let hub = hub.clone();
        let spawned = thread::Builder::new()
            .name(format!("conn-{conn}"))
            .spawn(move || serve(conn, stream, hub));
        if let Err(e) = spawned {
            log::line(format!("cannot start a thread for connection {conn}: {e}"));
        }
    }
}

fn serve(conn: ConnId, stream: UnixStream, hub: Sender<HubMsg>) {
    let Ok(write_half) = stream.try_clone() else {
        return;
    };
    let (out, out_rx) = channel();
    let slots = Arc::new(Slots::default());
    if hub
        .send(HubMsg::Connected {
            conn,
            out: out.clone(),
            slots: slots.clone(),
        })
        .is_err()
    {
        return;
    }
    log::line(format!("connection {conn} opened"));
    let writer = thread::Builder::new()
        .name(format!("conn-{conn}-w"))
        .spawn(move || write_loop(write_half, out_rx, &slots));
    if writer.is_ok() {
        read_loop(conn, stream, &hub, &out);
    }
    let _ = hub.send(HubMsg::Disconnected { conn });
    log::line(format!("connection {conn} closed"));
}

fn read_loop(conn: ConnId, stream: UnixStream, hub: &Sender<HubMsg>, out: &Sender<Outgoing>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut reader)
            .take(MAX_LINE_BYTES)
            .read_until(b'\n', &mut line)
        {
            Ok(0) | Err(_) => return,
            Ok(n) if n as u64 >= MAX_LINE_BYTES && !line.ends_with(b"\n") => {
                reply_error(out, Value::Null, ErrorKind::Parse, "line too long");
                return;
            }
            Ok(_) => {}
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let value: Value = match serde_json::from_slice(&line) {
            Ok(v) => v,
            Err(e) => {
                reply_error(out, Value::Null, ErrorKind::Parse, &e.to_string());
                continue;
            }
        };
        match serde_json::from_value::<Request>(value.clone()) {
            Ok(request) => {
                if hub.send(HubMsg::Request { conn, request }).is_err() {
                    return;
                }
            }
            Err(e) => {
                let id = value.get("id").cloned().unwrap_or(Value::Null);
                reply_error(out, id, ErrorKind::InvalidRequest, &e.to_string());
            }
        }
    }
}

fn reply_error(out: &Sender<Outgoing>, id: Value, kind: ErrorKind, message: &str) {
    let _ = out.send(Outgoing::Response(Response {
        jsonrpc: JsonRpc,
        id,
        outcome: Outcome::Error(RpcError::new(kind, message)),
    }));
}

fn write_loop(stream: UnixStream, rx: Receiver<Outgoing>, slots: &Slots) {
    let mut out = BufWriter::new(&stream);
    let mut sent = Sent::new();
    let mut round = rx.recv().ok();
    while let Some(first) = round {
        // Before the replies are drained: a screen taken here was put after the reply that
        // precedes it was queued, so the drain below always finds that reply.
        let pending = slots.take();
        // A wake-up found after the take belongs to a screen the take did not see. Dropping it
        // would leave that screen waiting for a wake-up that `woken` never lets through.
        let mut swallowed_wake = false;
        let mut next = Some(first);
        let mut is_first = true;
        while let Some(message) = next {
            let written = match message {
                Outgoing::Response(response) => serde_json::to_writer(&mut out, &response)
                    .map_err(std::io::Error::from)
                    .and_then(|()| out.write_all(b"\n")),
                Outgoing::Event(line) => out
                    .write_all(line.as_bytes())
                    .and_then(|()| out.write_all(b"\n")),
                Outgoing::Screens => {
                    swallowed_wake |= !is_first;
                    Ok(())
                }
            };
            if written.is_err() {
                let _ = stream.shutdown(Shutdown::Both);
                return;
            }
            is_first = false;
            next = rx.try_recv().ok();
        }
        if flush(pending, &mut sent, &mut out).is_err() || out.flush().is_err() {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        round = if swallowed_wake {
            Some(Outgoing::Screens)
        } else {
            rx.recv().ok()
        };
    }
}
