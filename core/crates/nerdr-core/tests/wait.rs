mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{
    Empty, EventsSubscribe, TerminalGet, TerminalInput, TerminalStart, TerminalWait,
};
use nerdr_core_protocol::terminal::{IdParams, StartParams, State, Terminal, WaitParams};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use std::collections::BTreeMap;
use std::sync::mpsc;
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

/// A program that reports its status the way Claude Code does.
fn report(state: &str) -> String {
    format!(r"printf '\033]7501;state={state}\007'")
}

fn start(conn: &mut Connection, script: &str) -> Terminal {
    conn.call::<TerminalStart>(&StartParams {
        command: vec!["sh".into(), "-c".into(), script.into()],
        cwd: "/tmp".into(),
        cols: None,
        rows: None,
        labels: BTreeMap::new(),
    })
    .unwrap()
}

fn line(conn: &mut Connection, id: &str) {
    conn.call::<TerminalInput>(&InputParams {
        id: id.into(),
        events: vec![InputEvent::Text { text: "\n".into() }],
    })
    .unwrap();
}

fn wait(
    conn: &mut Connection,
    id: &str,
    status: &[State],
    timeout_ms: Option<u64>,
    since_input: bool,
) -> Result<Terminal, Error> {
    conn.call::<TerminalWait>(&WaitParams {
        id: id.into(),
        status: status.to_vec(),
        timeout_ms,
        since_input,
    })
}

fn kind(result: Result<Terminal, Error>) -> ErrorKind {
    match result {
        Err(Error::Rpc(e)) => e.data.kind,
        other => panic!("expected an error, got {other:?}"),
    }
}

fn state_of(t: &Terminal) -> Option<State> {
    t.status.as_ref().map(|s| s.state)
}

#[test]
fn a_wait_ends_when_the_program_reports_the_state() {
    let core = core();
    let mut driver = core.connect();
    let script = format!("{}; read x; {}; read y", report("working"), report("idle"));
    let t = start(&mut driver, &script);
    let mut waiter = core.connect();
    let id = t.id.clone();
    let waiting = std::thread::spawn(move || wait(&mut waiter, &id, &[State::Idle], None, false));
    wait(&mut driver, &t.id, &[State::Working], Some(5000), false).unwrap();
    line(&mut driver, &t.id);
    let reached = waiting.join().unwrap().unwrap();
    assert_eq!(state_of(&reached), Some(State::Idle));
    line(&mut driver, &t.id);
}

#[test]
fn a_state_that_already_holds_answers_at_once() {
    let core = core();
    let mut conn = core.connect();
    let t = start(&mut conn, &format!("{}; read x", report("idle")));
    wait(&mut conn, &t.id, &[State::Idle], Some(5000), false).unwrap();
    let started = Instant::now();
    let again = wait(&mut conn, &t.id, &[State::Done, State::Idle], None, false).unwrap();
    assert_eq!(state_of(&again), Some(State::Idle));
    assert!(started.elapsed() < Duration::from_secs(1));
    line(&mut conn, &t.id);
}

#[test]
fn a_wait_that_runs_out_of_time_is_a_timeout() {
    let core = core();
    let mut conn = core.connect();
    let t = start(&mut conn, "read x");
    let started = Instant::now();
    let result = wait(&mut conn, &t.id, &[State::Idle], Some(200), false);
    assert_eq!(kind(result), ErrorKind::Timeout);
    assert!(started.elapsed() >= Duration::from_millis(200));
    line(&mut conn, &t.id);
}

#[test]
fn a_program_that_ends_while_waited_on_gives_exited_and_loses_its_working_status() {
    let core = core();
    let mut driver = core.connect();
    let t = start(&mut driver, &format!("{}; read x", report("working")));
    let mut waiter = core.connect();
    let id = t.id.clone();
    let waiting = std::thread::spawn(move || wait(&mut waiter, &id, &[State::Idle], None, false));
    wait(&mut driver, &t.id, &[State::Working], Some(5000), false).unwrap();
    line(&mut driver, &t.id);
    assert_eq!(kind(waiting.join().unwrap()), ErrorKind::Exited);
    let after = driver
        .call::<TerminalGet>(&IdParams { id: t.id.clone() })
        .unwrap();
    assert!(after.exit.is_some());
    assert_eq!(after.status, None);
    assert_eq!(
        kind(wait(&mut driver, &t.id, &[State::Idle], None, false)),
        ErrorKind::Exited
    );
}

#[test]
fn done_survives_the_exit_and_answers_a_wait_for_done() {
    let core = core();
    let mut driver = core.connect();
    let t = start(&mut driver, &format!("{}; read x", report("done")));
    wait(&mut driver, &t.id, &[State::Done], Some(5000), false).unwrap();
    let mut waiter = core.connect();
    let id = t.id.clone();
    let waiting = std::thread::spawn(move || wait(&mut waiter, &id, &[State::Error], None, false));
    line(&mut driver, &t.id);
    assert_eq!(kind(waiting.join().unwrap()), ErrorKind::Exited);
    let again = wait(&mut driver, &t.id, &[State::Done], None, false).unwrap();
    assert_eq!(state_of(&again), Some(State::Done));
}

#[test]
fn since_input_skips_the_status_from_before_the_input() {
    let core = core();
    let mut driver = core.connect();
    let script = format!(
        "{}; read x; {}; read y; {}; read z",
        report("idle"),
        report("working"),
        report("idle")
    );
    let t = start(&mut driver, &script);
    wait(&mut driver, &t.id, &[State::Idle], Some(5000), true).unwrap();
    line(&mut driver, &t.id);

    let mut waiter = core.connect();
    let id = t.id.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(wait(&mut waiter, &id, &[State::Idle], Some(10_000), true));
    });
    wait(&mut driver, &t.id, &[State::Working], Some(5000), false).unwrap();
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "the idle from before the input answered"
    );
    line(&mut driver, &t.id);
    let reached = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(state_of(&reached), Some(State::Idle));
    line(&mut driver, &t.id);
}

#[test]
fn a_subscriber_sees_blocked_and_then_working_again() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    watcher.call::<EventsSubscribe>(&Empty {}).unwrap();
    let script = format!(
        r"{}; read x; printf '\033]7501;state=blocked:kind=permission:app=claude-code:msg=RWRpdCBhLnJz\007'; read y; {}; read z",
        report("working"),
        report("working")
    );
    let t = start(&mut driver, &script);
    let mut seen: Vec<(String, Option<String>)> = Vec::new();
    while seen.len() < 3 {
        let n = watcher.notification().unwrap();
        if n.method != "events.status" {
            continue;
        }
        let state = n.params["status"]["state"].as_str().map(String::from);
        let kind = n.params["status"]["kind"].as_str().map(String::from);
        seen.push((state.unwrap(), kind));
        if seen.len() < 3 {
            line(&mut driver, &t.id);
        }
    }
    assert_eq!(
        seen,
        [
            ("working".to_string(), None),
            ("blocked".to_string(), Some("permission".to_string())),
            ("working".to_string(), None),
        ]
    );
    line(&mut driver, &t.id);
}

#[test]
fn an_input_the_program_never_got_does_not_change_what_since_input_waits_for() {
    let core = core();
    let mut conn = core.connect();
    let t = start(&mut conn, &format!("{}; read x", report("idle")));
    wait(&mut conn, &t.id, &[State::Idle], Some(5000), false).unwrap();
    let refused = conn.call::<TerminalInput>(&InputParams {
        id: t.id.clone(),
        events: vec![InputEvent::Paste {
            text: "a\nb".into(),
            allow_unsafe: false,
        }],
    });
    assert_eq!(
        kind(refused.map(|_| unreachable!())),
        ErrorKind::UnsafePaste
    );
    conn.call::<TerminalInput>(&InputParams {
        id: t.id.clone(),
        events: vec![],
    })
    .unwrap();
    let started = Instant::now();
    let reached = wait(&mut conn, &t.id, &[State::Idle], Some(5000), true).unwrap();
    assert_eq!(state_of(&reached), Some(State::Idle));
    assert!(started.elapsed() < Duration::from_secs(2));
    line(&mut conn, &t.id);
}

#[test]
fn changed_rises_between_reports_and_get_agrees_with_the_event() {
    let core = core();
    let mut watcher = core.connect();
    let mut driver = core.connect();
    watcher.call::<EventsSubscribe>(&Empty {}).unwrap();
    let script = format!("{}; read x; {}; read y", report("working"), report("done"));
    let t = start(&mut driver, &script);
    let mut changed = Vec::new();
    while changed.len() < 2 {
        let n = watcher.notification().unwrap();
        if n.method != "events.status" {
            continue;
        }
        changed.push(n.params["status"]["changed"].as_u64().unwrap());
        if changed.len() < 2 {
            std::thread::sleep(Duration::from_millis(50));
            line(&mut driver, &t.id);
        }
    }
    assert!(changed[0] > 0);
    assert!(changed[1] >= changed[0] + 50, "{changed:?}");
    let got = driver
        .call::<TerminalGet>(&IdParams { id: t.id.clone() })
        .unwrap();
    assert_eq!(got.status.unwrap().changed, changed[1]);
    line(&mut driver, &t.id);
}
