use crate::{dirs, server};
use nerdr_core_protocol::{paths, Connection, Error};
use std::fs::{File, TryLockError};
use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const START_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum StartError {
    Path(String),
    Io(io::Error),
    Hello(Error),
    Exited {
        status: String,
        message: String,
        log: PathBuf,
    },
    Timeout {
        log: PathBuf,
    },
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Path(e) => write!(f, "{e}"),
            StartError::Io(e) => write!(f, "{e}"),
            StartError::Hello(e) => write!(f, "hello failed: {e}"),
            StartError::Exited {
                status,
                message,
                log,
            } if !message.is_empty() => {
                write!(
                    f,
                    "the core exited with {status} before listening: {message} (log: {})",
                    log.display()
                )
            }
            StartError::Exited { status, log, .. } => write!(
                f,
                "the core exited with {status} before listening; see {}",
                log.display()
            ),
            StartError::Timeout { log } => write!(
                f,
                "the core did not start listening within {}s; see {}",
                START_TIMEOUT.as_secs(),
                log.display()
            ),
        }
    }
}

impl std::error::Error for StartError {}

/// The child is `Some` when this call started the core, so a test can stop
/// exactly the process it started.
pub fn connect_or_start(exe: &Path) -> Result<(Connection, Option<Child>), StartError> {
    let socket = paths::socket_path().map_err(|e| StartError::Path(e.to_string()))?;
    match connect(&socket) {
        Ok(conn) => return Ok((conn, None)),
        Err(StartError::Io(e)) if not_listening(&e) => {}
        Err(e) => return Err(e),
    }

    let mut child = spawn(exe).map_err(StartError::Io)?;
    let started = Instant::now();
    loop {
        match connect(&socket) {
            Ok(conn) => return Ok((conn, Some(child))),
            Err(StartError::Io(e)) if not_listening(&e) => {}
            Err(e) => return Err(e),
        }
        // Losing a race against another client's core ends in exit code 1
        // while the winner holds the lock, which it takes before it listens.
        if let Some(status) = child.try_wait().map_err(StartError::Io)? {
            if !locked_by_another_core(&socket) {
                return match connect(&socket) {
                    Ok(conn) => Ok((conn, Some(child))),
                    Err(_) => Err(StartError::Exited {
                        status: status.to_string(),
                        message: read_stderr(&mut child),
                        log: log_path(),
                    }),
                };
            }
        }
        if started.elapsed() > START_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(StartError::Timeout { log: log_path() });
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The core's stderr is this pipe until it redirects to the log, so what it
/// wrote before that is only here.
fn read_stderr(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut text);
    }
    text.trim().to_string()
}

fn locked_by_another_core(socket: &Path) -> bool {
    File::open(server::lock_path(socket))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

fn not_listening(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

fn connect(socket: &Path) -> Result<Connection, StartError> {
    let stream = UnixStream::connect(socket).map_err(StartError::Io)?;
    stream
        .set_read_timeout(Some(HELLO_TIMEOUT))
        .map_err(StartError::Io)?;
    let reset = stream.try_clone().map_err(StartError::Io)?;
    let mut conn = Connection::new(stream).map_err(StartError::Io)?;
    conn.hello().map_err(StartError::Hello)?;
    reset.set_read_timeout(None).map_err(StartError::Io)?;
    Ok(conn)
}

/// `setsid` keeps the core alive when the client's terminal closes, and `/`
/// keeps it from holding a directory that is later deleted. The environment
/// is passed on as it is: the core cleans it itself.
fn spawn(exe: &Path) -> io::Result<Child> {
    let mut command = Command::new(exe);
    command
        .arg("server")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // SAFETY: setsid is async-signal-safe, which is what pre_exec requires.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn()
}

fn log_path() -> PathBuf {
    let session = paths::session().unwrap_or_default();
    dirs::state_dir(&|k| std::env::var_os(k), &session)
        .unwrap_or_default()
        .join("core.log")
}
