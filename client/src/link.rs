//! The connection to nerdr-core: finds the binary, starts the core when needed
//! and talks to it. One reader thread tells replies from events, so screens and
//! events can keep coming while calls go out with an id.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use nerdr_core_protocol::rpc::{JsonRpc, Outcome, Request, Response, RpcError};
use nerdr_core_protocol::{Connection, Method, paths};
use serde_json::Value;

use crate::event::Event;

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const BINARY_NAME: &str = "nerdr-core";

/// What a reply is matched to, from `Link::call`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CallId(u64);

impl CallId {
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Why `connect` failed. The views write the text, so the user gets it in Norwegian.
#[derive(Debug)]
pub enum ConnectError {
    /// The core binary could not be run.
    CoreNotRunnable { binary: PathBuf, source: io::Error },
    /// The core ran and failed to start listening. `message` is what it wrote, and is empty when it wrote nothing.
    CoreFailed { binary: PathBuf, status: ExitStatus, message: String },
    /// The core was started and still does not listen.
    CoreDidNotStart,
    /// The core listens but did not answer the first call.
    HelloFailed(String),
    Io(io::Error),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::CoreNotRunnable { binary, source } => {
                write!(f, "Could not find or start {}: {source}", binary.display())
            }
            ConnectError::CoreFailed { message, .. } if !message.is_empty() => f.write_str(message),
            ConnectError::CoreFailed { binary, status, .. } => write!(f, "{} exited with {status}", binary.display()),
            ConnectError::CoreDidNotStart => f.write_str("the core did not start"),
            ConnectError::HelloFailed(e) => write!(f, "hello to the core failed: {e}"),
            ConnectError::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        ConnectError::Io(e)
    }
}

impl From<ConnectError> for io::Error {
    fn from(e: ConnectError) -> Self {
        match e {
            ConnectError::CoreNotRunnable { ref source, .. } => io::Error::new(source.kind(), e.to_string()),
            ConnectError::Io(e) => e,
            other => io::Error::other(other.to_string()),
        }
    }
}

type ConnectResult<T> = Result<T, ConnectError>;

#[derive(Debug)]
pub enum Message {
    Reply {
        id: CallId,
        result: Result<Value, RpcError>,
    },
    /// Read in the reader thread, so the screens are not read on the thread that draws.
    Event(Event),
    /// A line from the core that could not be read. Reading continues.
    Invalid(String),
    /// The connection to the core ended. Nothing comes after this.
    Closed(CloseReason),
}

/// Why the connection ended. The views write the text.
#[derive(Debug)]
pub enum CloseReason {
    CoreClosed,
    ReadFailed(io::Error),
}

impl std::fmt::Display for CloseReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CloseReason::CoreClosed => f.write_str("The core closed the connection"),
            CloseReason::ReadFailed(e) => write!(f, "Could not read from the core: {e}"),
        }
    }
}

/// A core that is still running when nerdr is updated, and that something new may
/// fail against until it is replaced. The views write the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionMismatch {
    pub core: String,
    pub bundled: String,
}

impl VersionMismatch {
    fn between(core: &str, bundled: &str) -> Option<VersionMismatch> {
        (core != bundled).then(|| VersionMismatch { core: core.into(), bundled: bundled.into() })
    }
}

/// Whether a core that is not listening is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfDown {
    Start,
    Leave,
}

/// The writing side. The reading side is the channel `connect` gives back.
pub struct Link {
    writer: UnixStream,
    next_id: u64,
    mismatch: Option<VersionMismatch>,
}

impl Link {
    pub fn call<M: Method>(&mut self, params: &M::Params) -> io::Result<CallId> {
        self.call_value(M::NAME, serde_json::to_value(params).map_err(io::Error::other)?)
    }

    /// For callers that already have the params as JSON.
    pub fn call_value(&mut self, method: &str, params: Value) -> io::Result<CallId> {
        let id = self.next_id;
        let request = Request { jsonrpc: JsonRpc, id: Some(id.into()), method: method.into(), params };
        let mut line = serde_json::to_string(&request).map_err(io::Error::other)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.next_id += 1;
        Ok(CallId(id))
    }

    pub fn version_mismatch(&self) -> Option<&VersionMismatch> {
        self.mismatch.as_ref()
    }
}

/// A nerdr-core to talk to: where it listens, and how one is started when none does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Core {
    socket: PathBuf,
    /// `NERDR_CORE_SESSION` for a core that is started. Without it the core takes the one in
    /// the environment, which a terminal in nerdr does not have, so the state stays its own.
    session: Option<String>,
    binary: Option<PathBuf>,
}

impl Core {
    /// The one `NERDR_CORE_SOCKET` or `NERDR_CORE_SESSION` points at. A terminal in nerdr has
    /// only the socket, and the session is its name, so a core started again from there does
    /// not get the state of `default`.
    pub fn from_env() -> io::Result<Core> {
        let socket = paths::socket_path().map_err(io::Error::other)?;
        Ok(Core::at(&socket).own_session(std::env::var_os("NERDR_CORE_SESSION"), std::env::var_os("NERDR_CORE_SOCKET")))
    }

    fn own_session(mut self, session: Option<OsString>, socket: Option<OsString>) -> Core {
        if session.is_none_or(|s| s.is_empty()) && socket.is_some_and(|s| !s.is_empty()) {
            self.session = Some(self.id());
        }
        self
    }

    /// Beside the one `from_env` reaches, so a test core's neighbours are not the user's.
    pub fn named(id: &str) -> io::Result<Core> {
        let socket = paths::socket_path().map_err(io::Error::other)?.with_file_name(format!("{id}.sock"));
        Ok(Core { session: Some(id.to_string()), ..Core::at(&socket) })
    }

    pub fn at(socket: &Path) -> Core {
        Core { socket: socket.to_path_buf(), session: None, binary: None }
    }

    /// Instead of the one `NERDR_CORE`, the folder of this binary or `PATH` gives.
    pub fn with_binary(self, binary: &Path) -> Core {
        Core { binary: Some(binary.to_path_buf()), ..self }
    }

    /// The name of the socket, as the core's `NERDR_CORE_SESSION` gives it.
    pub fn id(&self) -> String {
        self.session.clone().unwrap_or_else(|| self.socket.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()))
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The core does not say which process it is, but the socket does.
    pub fn pid(&self) -> io::Result<i32> {
        peer_pid(&UnixStream::connect(&self.socket)?)
    }

    fn binary(&self) -> PathBuf {
        self.binary.clone().unwrap_or_else(binary)
    }
}

/// Starts the core first if it is not listening.
pub fn connect(core: &Core) -> ConnectResult<(Link, Receiver<Message>)> {
    connect_or_start(core, IfDown::Start, open)?.ok_or(ConnectError::CoreDidNotStart)
}

/// For a client whose core closed the connection: the core that took over listens on the
/// same socket. One that is gone is not started again, since it would have nothing it ran.
pub fn connect_if_up(core: &Core) -> ConnectResult<Option<(Link, Receiver<Message>)>> {
    connect_or_start(core, IfDown::Leave, open)
}

/// For the commands, which make a few calls after each other and do not need the
/// reader thread. With `IfDown::Leave` the answer is `Ok(None)` when no core listens.
pub fn connect_blocking(core: &Core, if_down: IfDown) -> ConnectResult<Option<(Connection, Option<VersionMismatch>)>> {
    connect_or_start(core, if_down, |socket| hello(socket).map(|(_, c, m)| (c, m)))
}

/// How long the terminals get to go before the core is stopped anyway.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// Stops the terminals before the signal, so the list the core saves on it is empty, and a
/// core with the same name later has nothing to open again. Nothing to do when no core listens.
pub fn stop(core: &Core) -> io::Result<()> {
    use nerdr_core_protocol::methods::{Empty, TerminalList, TerminalStop};
    use nerdr_core_protocol::terminal::IdParams;
    let Ok((_, mut c, _)) = hello(&core.socket) else { return Ok(()) };
    let list = |c: &mut Connection| c.call::<TerminalList>(&Empty {}).map_err(io::Error::other);
    for t in list(&mut c)?.terminals {
        let _ = c.call::<TerminalStop>(&IdParams { id: t.id });
    }
    let until = std::time::Instant::now() + STOP_WAIT;
    while !list(&mut c)?.terminals.is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    let pid = core.pid()?;
    // SAFETY: a signal to a process, with no memory shared.
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn peer_pid(stream: &UnixStream) -> io::Result<i32> {
    use std::os::fd::AsRawFd;
    let mut pid: libc::pid_t = 0;
    let mut len = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` and `len` live through the call, and the length is the size of `pid`.
    let answer = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
    if answer != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(pid)
}

#[cfg(not(target_os = "macos"))]
fn peer_pid(stream: &UnixStream) -> io::Result<i32> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` live through the call, and the length is the size of `cred`.
    let answer = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
    if answer != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(cred.pid)
}

/// The core that came with this nerdr, also when `NERDR_CORE` points at another,
/// so an upgrade does not start the old one again.
pub fn bundled_binary() -> PathBuf {
    binary_from(None, std::env::current_exe().ok().as_deref(), std::env::var_os("PATH"))
}

fn connect_or_start<T>(core: &Core, if_down: IfDown, connect: impl Fn(&Path) -> ConnectResult<T>) -> ConnectResult<Option<T>> {
    match connect(&core.socket) {
        Err(ConnectError::Io(e)) if not_listening(&e) => {}
        other => return other.map(Some),
    }
    if if_down == IfDown::Leave {
        return Ok(None);
    }
    start_core(core)?;
    connect(&core.socket).map(Some)
}

fn not_listening(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused)
}

/// The rules for starting the core (setsid, `/`, the error before the log) live
/// only in the core, so `ls` makes it do that, and we show what it writes if it fails.
fn start_core(core: &Core) -> ConnectResult<()> {
    let binary = &core.binary();
    let mut command = Command::new(binary);
    command.args(["ls", "--json"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    command.env("NERDR_CORE_SOCKET", &core.socket);
    if let Some(session) = &core.session {
        command.env("NERDR_CORE_SESSION", session);
    }
    let output = command
        .output()
        .map_err(|source| ConnectError::CoreNotRunnable { binary: binary.to_path_buf(), source })?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let message = message.trim();
    Err(ConnectError::CoreFailed { binary: binary.to_path_buf(), status: output.status, message: message.to_string() })
}

/// The read timeout stays on the stream, so a call to a core that hangs does not
/// wait forever.
fn hello(socket: &Path) -> ConnectResult<(UnixStream, Connection, Option<VersionMismatch>)> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(HELLO_TIMEOUT))?;
    let mut connection = Connection::new(stream.try_clone()?)?;
    let hello = connection.hello().map_err(|e| ConnectError::HelloFailed(e.to_string()))?;
    let mismatch = VersionMismatch::between(&hello.core_version, nerdr_core_protocol::CORE_VERSION);
    Ok((stream, connection, mismatch))
}

fn open(socket: &Path) -> ConnectResult<(Link, Receiver<Message>)> {
    // The core sends nothing before the first call, so `Connection` does not
    // read anything that belongs to the reader thread.
    let (stream, _, mismatch) = hello(socket)?;
    stream.set_read_timeout(None)?;

    let (sender, receiver) = mpsc::channel();
    let read_stream = stream.try_clone()?;
    std::thread::Builder::new().name("core-reader".into()).spawn(move || read(read_stream, sender))?;
    Ok((Link { writer: stream, next_id: 1, mismatch }, receiver))
}

fn read(stream: UnixStream, sender: Sender<Message>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let end = loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break CloseReason::CoreClosed,
            Ok(_) => {
                line.pop_if(|b| *b == b'\n');
                if sender.send(parse(&line)).is_err() {
                    return;
                }
            }
            Err(e) => break CloseReason::ReadFailed(e),
        }
    };
    let _ = sender.send(Message::Closed(end));
}

fn parse(line: &[u8]) -> Message {
    let invalid = |why: String| Message::Invalid(format!("{why}: {}", String::from_utf8_lossy(line)));
    let value: Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(e) => return invalid(e.to_string()),
    };
    if value.get("method").is_some() && value.get("id").is_none() {
        return match serde_json::from_value(value) {
            Ok(notification) => Message::Event(Event::parse(notification)),
            Err(e) => invalid(e.to_string()),
        };
    }
    match serde_json::from_value::<Response>(value) {
        Ok(Response { id, outcome: Outcome::Result(v), .. }) => id
            .as_u64()
            .map_or_else(|| invalid("reply without an id".into()), |id| Message::Reply { id: CallId(id), result: Ok(v) }),
        Ok(Response { id, outcome: Outcome::Error(e), .. }) => match id.as_u64() {
            Some(id) => Message::Reply { id: CallId(id), result: Err(e) },
            None => invalid(format!("error without an id: {e}")),
        },
        Err(e) => invalid(e.to_string()),
    }
}

/// The core's binary: `NERDR_CORE`, else next to this binary, else in `PATH`.
/// If it is nowhere, only the name is returned, so the error at start says what
/// was tried.
pub(crate) fn binary() -> PathBuf {
    binary_from(std::env::var_os("NERDR_CORE"), std::env::current_exe().ok().as_deref(), std::env::var_os("PATH"))
}

fn binary_from(nerdr_core: Option<OsString>, this: Option<&Path>, path: Option<OsString>) -> PathBuf {
    if let Some(path) = nerdr_core.filter(|s| !s.is_empty()) {
        return PathBuf::from(path);
    }
    let next_to_this = this
        .and_then(Path::parent)
        .map(|folder| folder.join(BINARY_NAME))
        .filter(|path| path.is_file());
    if let Some(path) = next_to_this {
        return path;
    }
    path.iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join(BINARY_NAME))
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(BINARY_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    const REPLY: &str = r#"{"jsonrpc":"2.0","id":7,"result":{"x":1}}"#;
    const EVENT: &str = r#"{"jsonrpc":"2.0","method":"events.bell","params":{"id":"t1"}}"#;

    fn parse_all(lines: &[&str]) -> Vec<Message> {
        lines.iter().map(|l| parse(l.as_bytes())).collect()
    }

    #[test]
    fn replies_and_events_in_between_become_one_message_each() {
        let messages = parse_all(&[EVENT, REPLY, EVENT]);
        assert!(matches!(&messages[..], [
            Message::Event(Event::Bell(a)),
            Message::Reply { id: CallId(7), result: Ok(v) },
            Message::Event(Event::Bell(b)),
        ] if a == "t1" && b == "t1" && v == &json!({"x": 1})));
    }

    #[test]
    fn an_error_reply_keeps_the_id_and_the_kind() {
        let line = r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32000,"message":"ingen t9","data":{"kind":"not_found"}}}"#;
        let messages = parse_all(&[line]);
        assert!(
            matches!(&messages[..], [Message::Reply { id: CallId(3), result: Err(e) }]
            if e.data.kind == nerdr_core_protocol::ErrorKind::NotFound)
        );
    }

    #[test]
    fn a_core_of_another_version_gives_a_mismatch() {
        assert_eq!(VersionMismatch::between("0.15.1", "0.15.1"), None);
        assert_eq!(
            VersionMismatch::between("0.15.0", "0.15.1"),
            Some(VersionMismatch { core: "0.15.0".into(), bundled: "0.15.1".into() })
        );
    }

    #[test]
    fn an_invalid_line_and_a_reply_without_an_id_are_invalid() {
        let messages = parse_all(&["not json", r#"{"jsonrpc":"2.0","id":null,"result":{}}"#, REPLY]);
        assert!(matches!(
            &messages[..],
            [Message::Invalid(_), Message::Invalid(_), Message::Reply { id: CallId(7), .. }]
        ));
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nc-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn nerdr_core_in_the_environment_wins() {
        let path = binary_from(Some("/et/sted/kjerne".into()), None, None);
        assert_eq!(path, PathBuf::from("/et/sted/kjerne"));
    }

    #[test]
    fn the_binary_next_to_this_one_goes_before_path() {
        let next_to = folder("next-to");
        let in_path = folder("in-path");
        fs::write(next_to.join(BINARY_NAME), "").unwrap();
        fs::write(in_path.join(BINARY_NAME), "").unwrap();
        let path = binary_from(Some("".into()), Some(&next_to.join("nerdr")), Some(in_path.clone().into_os_string()));
        assert_eq!(path, next_to.join(BINARY_NAME));
    }

    #[test]
    fn the_binary_is_found_in_path_and_otherwise_the_name_is_returned() {
        let in_path = folder("path-alone");
        let empty = folder("empty");
        fs::write(in_path.join(BINARY_NAME), "").unwrap();
        let path = std::env::join_paths([&empty, &in_path]).unwrap();
        assert_eq!(binary_from(None, Some(&empty.join("nerdr")), Some(path)), in_path.join(BINARY_NAME));
        assert_eq!(
            binary_from(None, Some(&empty.join("nerdr")), Some(empty.into_os_string())),
            PathBuf::from(BINARY_NAME)
        );
    }

    #[test]
    fn a_missing_binary_gives_an_error_that_says_which() {
        let socket = folder("missing").join("k.sock");
        let Err(e) = connect(&Core::at(&socket).with_binary(Path::new("/finnes/ikke/nerdr-core"))) else {
            panic!("expected an error");
        };
        assert!(e.to_string().contains("/finnes/ikke/nerdr-core"), "{e}");
    }

    #[test]
    fn a_core_by_id_listens_beside_the_one_in_the_environment() {
        let core = Core::named("fagdag").unwrap();
        assert_eq!(core.socket().file_name().unwrap(), "fagdag.sock");
        assert_eq!(core.socket().parent(), paths::socket_path().unwrap().parent());
        assert_eq!(core.id(), "fagdag");
        assert_eq!(Core::at(Path::new("/tmp/x/jobb.sock")).id(), "jobb");
    }

    #[test]
    fn a_core_started_from_a_terminal_in_nerdr_keeps_its_own_state() {
        let core = || Core::at(Path::new("/tmp/n/fagdag.sock"));
        let from_terminal = core().own_session(None, Some("/tmp/n/fagdag.sock".into()));
        assert_eq!(from_terminal.session.as_deref(), Some("fagdag"));
        assert_eq!(core().own_session(Some("test-1".into()), Some("/tmp/n/fagdag.sock".into())).session, None);
        assert_eq!(core().own_session(None, None).session, None);
    }

    #[test]
    fn leaving_a_core_that_is_down_gives_none() {
        let socket = folder("down").join("k.sock");
        let result = connect_or_start(&Core::at(&socket).with_binary(Path::new("/finnes/ikke")), IfDown::Leave, open);
        assert!(matches!(result, Ok(None)));
    }

    #[test]
    fn the_pid_of_the_one_listening_on_the_socket() {
        let dir = std::env::temp_dir().join(format!("nerdr-pid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("s");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert_eq!(Core::at(&socket).pid().unwrap(), std::process::id() as i32);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
