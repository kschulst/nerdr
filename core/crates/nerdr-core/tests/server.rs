mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::methods::{Hello, HelloParams, PROTOCOL_VERSION};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[test]
fn two_clients_get_their_own_replies() {
    let s = Scratch::new();
    let _core = Kill(s.command().spawn().unwrap());
    let mut first = s.wait_until_listening();
    let mut second = s.connect().unwrap();

    let ask = |mut conn: nerdr_core_protocol::Connection| {
        std::thread::spawn(move || {
            for _ in 0..200 {
                let result = conn
                    .call::<Hello>(&HelloParams {
                        version: PROTOCOL_VERSION,
                    })
                    .unwrap();
                assert_eq!(result.version, PROTOCOL_VERSION);
            }
        })
    };
    first.hello().unwrap();
    second.hello().unwrap();
    let a = ask(first);
    let b = ask(second);
    a.join().unwrap();
    b.join().unwrap();
}

#[test]
fn a_stale_socket_is_replaced() {
    let s = Scratch::new();
    drop(UnixListener::bind(s.socket()).unwrap());
    assert!(s.socket().exists());
    let _core = Kill(s.command().spawn().unwrap());
    s.wait_until_listening().hello().unwrap();
}

#[test]
fn a_second_core_refuses_to_start() {
    let s = Scratch::new();
    let _core = Kill(s.command().spawn().unwrap());
    s.wait_until_listening();
    let status = s.command().status().unwrap();
    assert_eq!(status.code(), Some(1));
    s.connect().unwrap().hello().unwrap();
}

#[test]
fn logs_go_to_the_state_dir() {
    let s = Scratch::new();
    let _core = Kill(s.command().spawn().unwrap());
    s.wait_until_listening();
    let log = std::fs::read_to_string(s.log()).unwrap();
    assert!(
        log.contains(&format!("listening on {}", s.socket().display())),
        "{log}"
    );
}

#[test]
fn a_malformed_line_gets_a_parse_error_and_the_connection_survives() {
    let s = Scratch::new();
    let _core = Kill(s.command().spawn().unwrap());
    s.wait_until_listening();
    let mut stream = UnixStream::connect(s.socket()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"this is not json\n").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["id"], serde_json::Value::Null);
    assert_eq!(reply["error"]["data"]["kind"], "parse");

    stream
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3}\n")
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["id"], 3);
    assert_eq!(reply["error"]["data"]["kind"], "invalid_request");

    stream
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"hello\",\"params\":{\"version\":1}}\n",
        )
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(reply["id"], 4);
    assert!(reply["result"].is_object());
}

#[test]
fn an_open_socket_directory_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let s = Scratch::new();
    std::fs::set_permissions(&s.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let status = s.command().status().unwrap();
    assert_eq!(status.code(), Some(1));
    assert!(!s.socket().exists());
}
