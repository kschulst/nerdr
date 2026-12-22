//! An isolated nerdr-core for tests: its own session, socket and state under a
//! short temp folder, stopped by the pid we started. The user's `default` core is
//! never touched.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use nerdr_client::link::{Core, Link, Message, connect};

pub const WAIT: Duration = Duration::from_secs(10);
static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct IsolatedCore {
    pub socket: PathBuf,
    folder: PathBuf,
    child: Child,
}

impl IsolatedCore {
    pub fn start() -> IsolatedCore {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        // Short, so the socket stays under the limit of 104 bytes.
        let folder = PathBuf::from(format!("/tmp/nc-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("state")).unwrap();
        // The core refuses to listen in a folder others can read.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        let socket = folder.join("k.sock");
        let child = Command::new(core_binary())
            .arg("server")
            .env("NERDR_CORE_SESSION", format!("nerdr-test-{}-{n}", std::process::id()))
            .env("NERDR_CORE_SOCKET", &socket)
            .env("XDG_STATE_HOME", folder.join("state"))
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("could not start nerdr-core");
        let mut core = IsolatedCore { socket, folder, child };
        let start = Instant::now();
        while !core.socket.exists() {
            if let Some(status) = core.child.try_wait().unwrap() {
                panic!("the core exited before it listened: {status}");
            }
            assert!(start.elapsed() < WAIT, "the core did not start listening");
            std::thread::sleep(Duration::from_millis(20));
        }
        core
    }

    #[allow(dead_code)] // the test files use different parts
    pub fn exits_within(&mut self, wait: Duration) -> bool {
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if start.elapsed() > wait {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    pub fn connect(&self) -> (Link, Receiver<Message>) {
        // The core listens already, so the binary is not needed.
        connect(&Core::at(&self.socket)).expect("could not connect")
    }
}

impl Drop for IsolatedCore {
    fn drop(&mut self) {
        // SIGTERM to this pid only, so the core cleans up its terminals.
        let _ = Command::new("kill").arg(self.child.id().to_string()).status();
        let start = Instant::now();
        while self.child.try_wait().ok().flatten().is_none() {
            if start.elapsed() > WAIT {
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// `NERDR_CORE`, else the core is built in `target/kjerne` so we do not write in
/// another worktree's target folder. Built once per test process.
pub fn core_binary() -> PathBuf {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    static BUILD: Mutex<()> = Mutex::new(());
    BINARY
        .get_or_init(|| {
            if let Some(path) = std::env::var_os("NERDR_CORE").filter(|s| !s.is_empty()) {
                return PathBuf::from(path);
            }
            let _lock = BUILD.lock().unwrap();
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
            let target = root.join("target/kjerne");
            let status = Command::new("cargo")
                .args(["build", "--quiet", "-p", "nerdr-core", "--manifest-path"])
                .arg(root.join("Cargo.toml"))
                .arg("--target-dir")
                .arg(&target)
                .status()
                .expect("could not run cargo");
            assert!(status.success(), "building nerdr-core failed");
            target.join("debug/nerdr-core")
        })
        .clone()
}

/// Messages until `condition` gives `Some`. What came before it is dropped.
#[allow(dead_code)] // the test files use different parts
pub fn wait_for<T>(receiver: &Receiver<Message>, mut condition: impl FnMut(&Message) -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        let left = WAIT.checked_sub(start.elapsed()).expect("did not get the message in time");
        let message = receiver.recv_timeout(left).expect("did not get the message in time");
        if let Some(t) = condition(&message) {
            return t;
        }
    }
}
