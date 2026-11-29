mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{
    Empty, EventsSubscribe, TerminalAttach, TerminalGet, TerminalInput, TerminalLabel,
    TerminalResize, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::terminal::{
    AttachParams, IdParams, LabelParams, ListResult, ResizeParams, Role, StartParams, Terminal,
};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

struct Core {
    scratch: Scratch,
    _core: Kill,
}

fn core() -> Core {
    let scratch = Scratch::new();
    let core = Kill(scratch.command().spawn().unwrap());
    scratch.wait_until_listening();
    Core {
        scratch,
        _core: core,
    }
}

impl Core {
    fn connect(&self) -> Connection {
        let mut conn = self.scratch.connect().unwrap();
        conn.hello().unwrap();
        conn
    }
}

fn start(conn: &mut Connection, script: &str) -> Terminal {
    conn.call::<TerminalStart>(&StartParams {
        command: vec!["sh".into(), "-c".into(), script.into()],
        cwd: "/tmp".into(),
        cols: None,
        rows: None,
        ..Default::default()
    })
    .unwrap()
}

fn subscribe(conn: &mut Connection) -> ListResult {
    conn.call::<EventsSubscribe>(&Empty {}).unwrap()
}

fn next(conn: &mut Connection) -> (String, Value) {
    let n = conn.notification().unwrap();
    (n.method, n.params)
}

fn finish(conn: &mut Connection, id: &str) {
    conn.call::<TerminalInput>(&InputParams {
        id: id.into(),
        events: vec![InputEvent::Text { text: "\n".into() }],
    })
    .unwrap();
}

#[test]
fn a_subscriber_sees_a_terminal_start_get_a_label_resize_and_end() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    assert!(subscribe(&mut watcher).terminals.is_empty());

    let t = start(&mut driver, "read x");
    driver
        .call::<TerminalLabel>(&LabelParams {
            id: t.id.clone(),
            set: BTreeMap::from([("task".into(), "fix".into())]),
            remove: vec![],
        })
        .unwrap();
    driver
        .call::<TerminalAttach>(&AttachParams {
            id: t.id.clone(),
            role: Role::Control,
        })
        .unwrap();
    driver
        .call::<TerminalResize>(&ResizeParams {
            id: t.id.clone(),
            cols: 100,
            rows: 30,
        })
        .unwrap();
    finish(&mut driver, &t.id);
    let end = Instant::now() + Duration::from_secs(5);
    while driver
        .call::<TerminalGet>(&IdParams { id: t.id.clone() })
        .unwrap()
        .exit
        .is_none()
    {
        assert!(Instant::now() < end, "the program never exited");
        std::thread::sleep(Duration::from_millis(20));
    }
    driver
        .call::<TerminalStop>(&IdParams { id: t.id.clone() })
        .unwrap();

    let mut events = Vec::new();
    while events.last().map(|(m, _): &(String, Value)| m.as_str()) != Some("events.session_removed")
    {
        events.push(next(&mut watcher));
    }
    let names: Vec<&str> = events.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(
        names,
        [
            "events.session",
            "events.started",
            "events.labels",
            "events.size",
            "events.exited",
            "events.removed",
            "events.session_removed"
        ]
    );
    assert_eq!(events[0].1["id"], t.session);
    assert_eq!(events[1].1["id"], t.id);
    assert_eq!(events[1].1["start_cwd"], "/tmp");
    assert_eq!(events[2].1["labels"]["task"], "fix");
    assert_eq!(
        (events[3].1["cols"].as_u64(), events[3].1["rows"].as_u64()),
        (Some(100), Some(30))
    );
    assert_eq!(events[4].1["exit"]["code"], 0);
    assert_eq!(events[5].1["id"], t.id);
    assert_eq!(events[6].1["id"], t.session);
}

#[test]
fn a_terminal_that_exists_is_in_the_reply_and_gives_no_started() {
    let core = core();
    let mut driver = core.connect();
    let old = start(&mut driver, "read x");
    let mut watcher = core.connect();
    let listed = subscribe(&mut watcher);
    assert_eq!(listed.terminals.len(), 1);
    assert_eq!(listed.terminals[0].id, old.id);
    let again = subscribe(&mut watcher);
    assert_eq!(again.terminals.len(), 1);

    let new = start(&mut driver, "read x");
    assert_eq!(next(&mut watcher).0, "events.session");
    let (method, params) = next(&mut watcher);
    assert_eq!(
        (method.as_str(), params["id"].as_str()),
        ("events.started", Some(new.id.as_str()))
    );
    finish(&mut driver, &old.id);
    finish(&mut driver, &new.id);
}

#[test]
fn a_label_that_changes_nothing_is_not_an_event() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    subscribe(&mut watcher);
    let t = start(&mut driver, "read x");
    let label = |driver: &mut Connection, set: &[(&str, &str)], remove: &[&str]| {
        driver
            .call::<TerminalLabel>(&LabelParams {
                id: t.id.clone(),
                set: set
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                remove: remove.iter().map(|k| k.to_string()).collect(),
            })
            .map(|t| t.labels)
    };
    label(&mut driver, &[("a", "1")], &[]).unwrap();
    label(&mut driver, &[("a", "1")], &["missing"]).unwrap();
    let labels = label(&mut driver, &[], &["a"]).unwrap();
    assert!(labels.is_empty());

    let names: Vec<_> = (0..4).map(|_| next(&mut watcher)).collect();
    let names: Vec<(&str, &Value)> = names.iter().map(|(m, p)| (m.as_str(), p)).collect();
    assert_eq!(names[1].0, "events.started");
    assert_eq!(names[2].1["labels"]["a"], "1");
    assert_eq!(names[3].0, "events.labels");
    assert!(names[3].1["labels"].as_object().unwrap().is_empty());
    finish(&mut driver, &t.id);
}

#[test]
fn bad_label_calls_are_invalid_and_unknown_terminals_are_not_found() {
    let core = core();
    let mut conn = core.connect();
    let t = start(&mut conn, "read x");
    let kind = |r: Result<Terminal, Error>| match r {
        Err(Error::Rpc(e)) => e.data.kind,
        other => panic!("expected an error, got {other:?}"),
    };
    let call = |conn: &mut Connection, id: &str, set: &[(&str, &str)]| {
        conn.call::<TerminalLabel>(&LabelParams {
            id: id.into(),
            set: set
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            remove: vec![],
        })
    };
    assert_eq!(
        kind(call(&mut conn, &t.id, &[("a=b", "x")])),
        ErrorKind::Invalid
    );
    assert_eq!(
        kind(call(&mut conn, "t99", &[("a", "x")])),
        ErrorKind::NotFound
    );
    finish(&mut conn, &t.id);
}

#[test]
fn a_bell_is_an_event() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    subscribe(&mut watcher);
    let t = start(&mut driver, "printf '\\a'; read x");
    assert_eq!(next(&mut watcher).0, "events.session");
    assert_eq!(next(&mut watcher).0, "events.started");
    let (method, params) = next(&mut watcher);
    assert_eq!(
        (method.as_str(), params["id"].as_str()),
        ("events.bell", Some(t.id.as_str()))
    );
    finish(&mut driver, &t.id);
}

#[test]
fn a_title_is_an_event_and_stays_on_the_terminal() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    subscribe(&mut watcher);
    let t = start(&mut driver, r"printf '\033]0;Fix the tests\007'; read x");
    assert_eq!(next(&mut watcher).0, "events.session");
    assert_eq!(next(&mut watcher).0, "events.started");
    let (method, params) = next(&mut watcher);
    assert_eq!(method, "events.title");
    assert_eq!(params["id"], t.id.as_str());
    assert_eq!(params["title"], "Fix the tests");
    let now = driver
        .call::<TerminalGet>(&IdParams { id: t.id.clone() })
        .unwrap();
    assert_eq!(now.title, "Fix the tests");
    finish(&mut driver, &t.id);
}

#[test]
fn the_directory_follows_a_cd_without_osc_7() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    subscribe(&mut watcher);
    let t = start(&mut driver, "cd /usr; read x");
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let (method, params) = next(&mut watcher);
        if method == "events.cwd" {
            assert_eq!(params["cwd"], "/usr");
            break;
        }
        assert!(Instant::now() < end, "no cwd event");
    }
    let now = driver
        .call::<TerminalGet>(&IdParams { id: t.id.clone() })
        .unwrap();
    assert_eq!((now.cwd.as_str(), now.start_cwd.as_str()), ("/usr", "/tmp"));
    finish(&mut driver, &t.id);
}
