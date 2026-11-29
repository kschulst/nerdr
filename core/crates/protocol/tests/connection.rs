use nerdr_core_protocol::{Connection, Error, ErrorKind, PROTOCOL_VERSION};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = PathBuf::from(format!("/tmp/nc-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Listens on a temp socket and answers each request line with `reply(line)`;
/// `None` closes the connection.
fn serve(name: &str, reply: fn(&str) -> Option<String>) -> (TempDir, Connection) {
    let dir = TempDir::new(name);
    let path = dir.0.join("s.sock");
    let listener = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        for line in BufReader::new(stream).lines() {
            match reply(&line.unwrap()) {
                Some(r) => writeln!(writer, "{r}").unwrap(),
                None => return,
            }
        }
    });
    let stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    (dir, Connection::new(stream).unwrap())
}

#[test]
fn hello_round_trips() {
    let (_dir, mut conn) = serve("hello", |line| {
        assert_eq!(
            line,
            format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"version":{PROTOCOL_VERSION}}}}}"#
            )
        );
        Some(format!(
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"version":{PROTOCOL_VERSION},"core_version":"0.1.0"}}}}"#
        ))
    });
    let hello = conn.hello().unwrap();
    assert_eq!(
        (hello.version, hello.core_version.as_str()),
        (PROTOCOL_VERSION, "0.1.0")
    );
}

#[test]
fn error_reply_becomes_rpc_error() {
    let (_dir, mut conn) = serve("error", |_| {
        Some(r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"too old","data":{"kind":"version","hint":"upgrade"}}}"#.into())
    });
    match conn.hello() {
        Err(Error::Rpc(e)) => assert_eq!(e.data.kind, ErrorKind::Version),
        other => panic!("expected an rpc error, got {other:?}"),
    }
}

#[test]
fn reply_to_another_request_is_a_protocol_error() {
    let (_dir, mut conn) = serve("id", |_| {
        Some(r#"{"jsonrpc":"2.0","id":99,"result":{}}"#.into())
    });
    assert!(matches!(conn.hello(), Err(Error::Protocol(_))));
}

#[test]
fn closed_connection_is_reported() {
    let (_dir, mut conn) = serve("closed", |_| None);
    assert!(matches!(conn.hello(), Err(Error::Closed)));
}

#[test]
fn timeouts_come_from_the_stream() {
    let dir = TempDir::new("timeout");
    let path = dir.0.join("s.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    let stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut conn = Connection::new(stream).unwrap();
    assert!(matches!(conn.hello(), Err(Error::Io(_))));
}

#[test]
fn request_returns_fields_the_client_does_not_know() {
    let (_dir, mut conn) = serve("request", |_| {
        Some(r#"{"jsonrpc":"2.0","id":1,"result":{"a":1,"from_the_future":[true]}}"#.into())
    });
    let value = conn.request("x.y", serde_json::json!({})).unwrap();
    assert_eq!(value, serde_json::json!({"a":1,"from_the_future":[true]}));
}

const SCREEN: &str = r#"{"jsonrpc":"2.0","method":"terminal.screen","params":{"id":"t1"}}"#;

#[test]
fn a_notification_before_the_reply_is_kept_for_later() {
    let (_dir, mut conn) = serve("notify", |_| {
        Some(format!(
            r#"{SCREEN}
{{"jsonrpc":"2.0","id":1,"result":{{"version":{PROTOCOL_VERSION},"core_version":"0.1.0"}}}}"#
        ))
    });
    conn.hello().unwrap();
    let n = conn.notification().unwrap();
    assert_eq!(n.method, "terminal.screen");
    assert_eq!(n.params["id"], "t1");
}

#[test]
fn notifications_come_in_the_order_they_were_sent() {
    let (_dir, mut conn) = serve("order", |_| {
        Some(
            r#"{"jsonrpc":"2.0","method":"a"}
{"jsonrpc":"2.0","method":"b"}
{"jsonrpc":"2.0","id":1,"result":{}}
{"jsonrpc":"2.0","method":"c"}"#
                .to_string(),
        )
    });
    conn.request("x", serde_json::json!({})).unwrap();
    let methods: Vec<_> = (0..3)
        .map(|_| conn.notification().unwrap().method)
        .collect();
    assert_eq!(methods, ["a", "b", "c"]);
}

#[test]
fn waiting_for_a_notification_reports_a_closed_connection() {
    let (_dir, mut conn) = serve("notify-closed", |_| None);
    conn.request("x", serde_json::json!({})).ok();
    assert!(matches!(conn.notification(), Err(Error::Closed)));
}

#[test]
fn a_timeout_in_the_middle_of_a_multibyte_character_loses_nothing() {
    let (mut server, client) = UnixStream::pair().unwrap();
    client
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let mut conn = Connection::new(client).unwrap();
    let line =
        "{\"jsonrpc\":\"2.0\",\"method\":\"terminal.screen\",\"params\":{\"text\":\"æøå\"}}\n";
    let bytes = line.as_bytes();
    let split = line.find('ø').unwrap() + 1;
    server.write_all(&bytes[..split]).unwrap();
    assert!(matches!(
        conn.notification(),
        Err(Error::Io(e)) if matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        )
    ));
    server.write_all(&bytes[split..]).unwrap();
    let n = conn.notification().unwrap();
    assert_eq!(n.method, "terminal.screen");
    assert_eq!(n.params["text"], "æøå");
}
