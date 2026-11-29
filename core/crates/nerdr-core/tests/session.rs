mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::methods::{
    Empty, EventsSubscribe, SessionList, SessionRename, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::session::{RenameParams, Session};
use nerdr_core_protocol::terminal::{IdParams, StartParams, Terminal};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use std::sync::{Arc, Barrier};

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

fn params(session: Option<&str>, session_name: Option<&str>) -> StartParams {
    StartParams {
        command: vec!["sleep".into(), "30".into()],
        cwd: "/tmp".into(),
        session: session.map(String::from),
        session_name: session_name.map(String::from),
        ..Default::default()
    }
}

fn start(conn: &mut Connection, session: Option<&str>, session_name: Option<&str>) -> Terminal {
    conn.call::<TerminalStart>(&params(session, session_name))
        .unwrap()
}

fn sessions(conn: &mut Connection) -> Vec<Session> {
    conn.call::<SessionList>(&Empty {}).unwrap().sessions
}

fn stop(conn: &mut Connection, id: &str) {
    conn.call::<TerminalStop>(&IdParams { id: id.into() })
        .unwrap();
}

fn rename(conn: &mut Connection, id: &str, name: &str) -> Result<Session, Error> {
    conn.call::<SessionRename>(&RenameParams {
        id: id.into(),
        name: name.into(),
    })
}

fn kind(error: Error) -> ErrorKind {
    match error {
        Error::Rpc(e) => e.data.kind,
        other => panic!("expected an RPC error, got {other}"),
    }
}

#[test]
fn two_clients_that_start_at_once_with_one_name_get_two_names() {
    let core = core();
    let barrier = Arc::new(Barrier::new(2));
    let clients: Vec<_> = (0..2)
        .map(|_| {
            let mut conn = core.connect();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                start(&mut conn, None, Some("api"))
            })
        })
        .collect();
    let started: Vec<Terminal> = clients.into_iter().map(|c| c.join().unwrap()).collect();
    assert_ne!(started[0].session, started[1].session);

    let mut conn = core.connect();
    let unnamed = start(&mut conn, None, None);
    let mut names: Vec<String> = sessions(&mut conn).into_iter().map(|s| s.name).collect();
    names.sort();
    assert_eq!(names, ["api", "api-2", "tmp"]);
    for t in started.iter().chain([&unnamed]) {
        stop(&mut conn, &t.id);
    }
}

#[test]
fn a_terminal_joins_a_session_by_its_id() {
    let core = core();
    let mut conn = core.connect();
    let first = start(&mut conn, None, Some("api"));
    let second = start(&mut conn, Some(&first.session), None);
    assert_eq!(second.session, first.session);
    let subscribed = conn.call::<EventsSubscribe>(&Empty {}).unwrap();
    assert_eq!(
        subscribed.sessions,
        [Session {
            id: first.session.clone(),
            name: "api".into()
        }]
    );

    let unknown = conn
        .call::<TerminalStart>(&params(Some("s9"), None))
        .unwrap_err();
    assert_eq!(kind(unknown), ErrorKind::NotFound);
    let both = conn
        .call::<TerminalStart>(&params(Some(&first.session), Some("web")))
        .unwrap_err();
    assert_eq!(kind(both), ErrorKind::Invalid);
    let mut nowhere = params(None, Some("web"));
    nowhere.cwd = "/nonexistent-dir".into();
    assert_eq!(
        kind(conn.call::<TerminalStart>(&nowhere).unwrap_err()),
        ErrorKind::Invalid
    );
    assert_eq!(
        sessions(&mut conn).len(),
        1,
        "a failed start makes no session"
    );
    stop(&mut conn, &first.id);
    stop(&mut conn, &second.id);
}

#[test]
fn rename_refuses_a_name_another_session_has() {
    let core = core();
    let mut conn = core.connect();
    let api = start(&mut conn, None, Some("api"));
    let web = start(&mut conn, None, Some("web"));
    assert_eq!(
        kind(rename(&mut conn, &web.session, "api").unwrap_err()),
        ErrorKind::NameTaken
    );
    assert_eq!(rename(&mut conn, &api.session, "api").unwrap().name, "api");
    assert_eq!(
        rename(&mut conn, &api.session, "backend").unwrap().name,
        "backend"
    );
    let names: Vec<String> = sessions(&mut conn).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["backend", "web"]);
    stop(&mut conn, &api.id);
    stop(&mut conn, &web.id);
}

#[test]
fn a_subscriber_sees_a_session_made_renamed_and_gone_with_its_last_terminal() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    watcher.call::<EventsSubscribe>(&Empty {}).unwrap();

    let a = start(&mut driver, None, Some("api"));
    let b = start(&mut driver, Some(&a.session), None);
    rename(&mut driver, &a.session, "api").unwrap();
    rename(&mut driver, &a.session, "backend").unwrap();
    stop(&mut driver, &a.id);
    assert_eq!(sessions(&mut driver).len(), 1);
    stop(&mut driver, &b.id);
    assert!(sessions(&mut driver).is_empty());

    let mut events = Vec::new();
    while events
        .last()
        .map(|(m, _): &(String, serde_json::Value)| m.as_str())
        != Some("events.session_removed")
    {
        let n = watcher.notification().unwrap();
        events.push((n.method, n.params));
    }
    let names: Vec<&str> = events.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(
        names,
        [
            "events.session",
            "events.started",
            "events.started",
            "events.session",
            "events.exited",
            "events.removed",
            "events.exited",
            "events.removed",
            "events.session_removed",
        ]
    );
    assert_eq!(events[0].1, serde_json::json!({"id": "s1", "name": "api"}));
    assert_eq!(events[1].1["session"], "s1");
    assert_eq!(
        events[3].1,
        serde_json::json!({"id": "s1", "name": "backend"})
    );
    assert_eq!(events[8].1, serde_json::json!({"id": "s1"}));

    let c = start(&mut driver, None, Some("api"));
    assert_eq!(
        c.session, "s2",
        "the id of a session that is gone is not reused"
    );
    stop(&mut driver, &c.id);
}
