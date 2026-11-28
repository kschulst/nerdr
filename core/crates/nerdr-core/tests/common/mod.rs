#![allow(dead_code)]

use nerdr_core_protocol::Connection;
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
