#![allow(dead_code)]

use nerdr_core_protocol::display::{Colors, DisplaySetParams, Rgb};
use nerdr_core_protocol::methods::{TerminalRead, TerminalResize, TerminalStart};
use nerdr_core_protocol::screen::{Screen, ScreenParams};
use nerdr_core_protocol::terminal::{ReadParams, ResizeParams, StartParams, Terminal};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const BIN: &str = env!("CARGO_BIN_EXE_nerdr-core");

/// A short directory under /tmp: macOS allows only 104 bytes in a socket path.
pub struct Scratch {
    pub dir: PathBuf,
    pub session: String,
}

impl Scratch {
    pub fn new() -> Scratch {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let name = format!("nct-{}-{n}", std::process::id());
        let dir = PathBuf::from("/tmp").join(&name);
        let _ = fs::remove_dir_all(&dir);
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Scratch { dir, session: name }
    }

    pub fn socket(&self) -> PathBuf {
        self.dir.join("s.sock")
    }

    pub fn state(&self) -> PathBuf {
        self.dir.join("state")
    }

    pub fn log(&self) -> PathBuf {
        self.state()
            .join("nerdr-core")
            .join(&self.session)
            .join("core.log")
    }

    pub fn command(&self) -> Command {
        let mut c = Command::new(BIN);
        c.arg("server")
            .env("NERDR_CORE_SOCKET", self.socket())
            .env("NERDR_CORE_SESSION", &self.session)
            .env("XDG_STATE_HOME", self.state())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }

    pub fn connect(&self) -> Option<Connection> {
        let stream = UnixStream::connect(self.socket()).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        Connection::new(stream).ok()
    }

    pub fn wait_until_listening(&self) -> Connection {
        let start = Instant::now();
        loop {
            if let Some(c) = self.connect() {
                return c;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "the core never listened"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Ok(log) = fs::read_to_string(self.log()) {
                eprintln!("core.log:\n{log}");
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Stops exactly the process it was given, never one found by name.
pub struct Kill(pub Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Core {
    pub scratch: Scratch,
    pub server: Kill,
    pub conn: Connection,
}

pub fn core() -> Core {
    core_with(|c| c)
}

pub fn core_with(configure: impl FnOnce(Command) -> Command) -> Core {
    let scratch = Scratch::new();
    let core = Kill(configure(scratch.command()).spawn().unwrap());
    let mut conn = scratch.wait_until_listening();
    conn.hello().unwrap();
    Core {
        scratch,
        server: core,
        conn,
    }
}

impl Core {
    pub fn connect(&self) -> Connection {
        let mut conn = self.scratch.connect().unwrap();
        conn.hello().unwrap();
        conn
    }
}

pub fn start(conn: &mut Connection, script: &str) -> Terminal {
    conn.call::<TerminalStart>(&StartParams {
        command: vec!["sh".into(), "-c".into(), script.into()],
        cwd: "/tmp".into(),
        ..Default::default()
    })
    .unwrap()
}

pub fn read(conn: &mut Connection, id: &str) -> String {
    conn.call::<TerminalRead>(&ReadParams {
        id: id.into(),
        lines: None,
    })
    .unwrap()
    .text
}

pub fn trimmed(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().to_string()
}

/// What a client sees, trimmed the way `terminal.read` is compared in the screen tests.
pub fn screen_text(screen: &Screen) -> String {
    let lines: Vec<String> = screen
        .rows
        .iter()
        .map(|r| {
            r.runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect();
    lines.join("\n").trim_end().to_string()
}

pub fn kind(error: Error) -> ErrorKind {
    match error {
        Error::Rpc(e) => e.data.kind,
        other => panic!("expected an RPC error, got {other}"),
    }
}

/// Long because only a failing test waits it out, and the slow-client test writes a megabyte.
pub fn wait_for_text(conn: &mut Connection, id: &str, wanted: &str) -> String {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let text = read(conn, id);
        if text.contains(wanted) {
            return text;
        }
        assert!(
            Instant::now() < end,
            "never saw {wanted:?}; screen was {text:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn resize(conn: &mut Connection, id: &str, cols: u16, rows: u16) -> Result<Terminal, Error> {
    conn.call::<TerminalResize>(&ResizeParams {
        id: id.into(),
        cols,
        rows,
    })
}

pub fn display(background: u8) -> DisplaySetParams {
    let c = Rgb {
        r: background,
        g: background,
        b: background,
    };
    DisplaySetParams {
        colors: Colors {
            foreground: Some(Rgb { r: 0, g: 0, b: 0 }),
            background: Some(c),
            ..Colors::default()
        },
        cell_px: None,
    }
}

pub fn next_screen(conn: &mut Connection) -> ScreenParams {
    let n = conn.notification().unwrap();
    assert_eq!(n.method, "terminal.screen");
    serde_json::from_value(n.params).unwrap()
}

/// Asks for the background color and prints the answer as `got=...`.
pub const ASK_BACKGROUND: &str = r#"stty raw -echo; printf '\033]11;?\007'; printf 'got=%s\n' "$(dd bs=1 count=24 2>/dev/null | od -An -c | tr -d ' \n')""#;
