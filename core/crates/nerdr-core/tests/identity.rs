mod common;

use common::{Kill, Scratch, BIN};
use nerdr_core_protocol::identity::{CoreListResult, CoreRenameParams};
use nerdr_core_protocol::methods::{CoreGet, CoreRename, Empty};
use nerdr_core_protocol::Connection;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn connect(socket: &Path) -> Connection {
    let start = Instant::now();
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut conn = Connection::new(stream).unwrap();
            conn.hello().unwrap();
            return conn;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the core never listened"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn list(scratch: &Scratch, socket: &Path, all: bool) -> CoreListResult {
    let mut command = Command::new(BIN);
    command
        .args(["list", "--json"])
        .env("NERDR_CORE_SOCKET", socket)
        .env("NERDR_CORE_SESSION", &scratch.session)
        .env("XDG_STATE_HOME", scratch.state());
    if all {
        command.arg("--all");
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn a_named_core_is_listed_also_after_it_stops() {
    let scratch = Scratch::new();
    // As beside the others, so `list` finds it by its id.
    let socket = scratch.dir.join(format!("{}.sock", scratch.session));
    let server = Kill(
        scratch
            .command()
            .env("NERDR_CORE_SOCKET", &socket)
            .spawn()
            .unwrap(),
    );
    let mut conn = connect(&socket);
    assert_eq!(conn.call::<CoreGet>(&Empty {}).unwrap().name, None);
    let info = conn
        .call::<CoreRename>(&CoreRenameParams {
            name: "fagdag".into(),
        })
        .unwrap();
    assert_eq!(
        (info.id.as_str(), info.name.as_deref()),
        (scratch.session.as_str(), Some("fagdag"))
    );
    // Left by a core started for a test, which never got a name.
    std::fs::create_dir_all(scratch.state().join("nerdr-core").join("probe1")).unwrap();

    let running = list(&scratch, &socket, false);
    assert_eq!(running.cores.len(), 1, "{running:?}");
    let core = &running.cores[0];
    assert!(core.running);
    assert_eq!(
        (core.name.as_deref(), core.terminals),
        (Some("fagdag"), Some(0))
    );

    let forget = |id: &str| {
        Command::new(BIN)
            .args(["forget", id])
            .env("NERDR_CORE_SOCKET", &socket)
            .env("XDG_STATE_HOME", scratch.state())
            .output()
            .unwrap()
    };
    assert!(
        !forget(&scratch.session).status.success(),
        "a running core is not forgotten"
    );

    drop(conn);
    drop(server);
    let stopped = list(&scratch, &socket, false);
    assert_eq!(stopped.cores.len(), 1, "{stopped:?}");
    assert!(!stopped.cores[0].running);
    assert_eq!(stopped.cores[0].name.as_deref(), Some("fagdag"));
    assert_eq!(list(&scratch, &socket, true).cores.len(), 2);

    assert!(forget(&scratch.session).status.success());
    let left = list(&scratch, &socket, true);
    assert_eq!(
        left.cores.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["probe1"]
    );
}
