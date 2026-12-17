mod common;

use common::{wait_for_text, Kill, Scratch};
use nerdr_core_protocol::methods::{Empty, RestoreTake, TerminalGet, TerminalStart, TerminalStop};
use nerdr_core_protocol::terminal::{IdParams, StartParams};
use nerdr_core_protocol::Connection;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn serve(scratch: &Scratch) -> (Kill, Connection) {
    let core = Kill(scratch.command().spawn().unwrap());
    let mut conn = scratch.wait_until_listening();
    conn.hello().unwrap();
    (core, conn)
}

fn stop(core: &mut Kill) {
    unsafe { libc::kill(core.0.id() as i32, libc::SIGTERM) };
    let end = Instant::now() + Duration::from_secs(10);
    while core.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "the core never exited");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn sh(script: &str) -> StartParams {
    StartParams {
        command: vec!["sh".into(), "-c".into(), script.into()],
        cwd: "/tmp".into(),
        ..Default::default()
    }
}

#[test]
fn the_next_core_hands_out_what_ran_once_with_its_screen() {
    let scratch = Scratch::new();
    let (mut first, mut conn) = serve(&scratch);
    let started = conn
        .call::<TerminalStart>(&StartParams {
            session_name: Some("api".into()),
            labels: BTreeMap::from([("k".into(), "v".into())]),
            ..sh(r"printf 'before\n\033[31mred\033[0m\n'; exec sleep 30")
        })
        .unwrap();
    wait_for_text(&mut conn, &started.id, "red");
    stop(&mut first);

    let (_second, mut conn) = serve(&scratch);
    let previous = conn
        .call::<RestoreTake>(&Empty {})
        .unwrap()
        .previous
        .unwrap();
    assert_eq!(previous.terminals.len(), 1);
    let old = &previous.terminals[0];
    assert_eq!(
        (old.id.as_str(), old.labels.get("k").map(String::as_str)),
        ("t1", Some("v"))
    );
    assert_eq!(previous.sessions[0].name, "api");
    assert!(conn
        .call::<RestoreTake>(&Empty {})
        .unwrap()
        .previous
        .is_none());

    let again = conn
        .call::<TerminalStart>(&StartParams {
            replay: Some(old.id.clone()),
            ..sh("echo after; exec sleep 30")
        })
        .unwrap();
    let text = wait_for_text(&mut conn, &again.id, "after");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines, ["before", "red", "after"]);
}

#[test]
fn a_shell_that_ended_and_was_stopped_just_before_keeps_its_screen() {
    let scratch = Scratch::new();
    let (mut first, mut conn) = serve(&scratch);
    let started = conn.call::<TerminalStart>(&sh("echo ended")).unwrap();
    let id = IdParams { id: started.id };
    let end = Instant::now() + Duration::from_secs(10);
    while conn.call::<TerminalGet>(&id).unwrap().exit.is_none() {
        assert!(Instant::now() < end, "the shell never exited");
        std::thread::sleep(Duration::from_millis(20));
    }
    conn.call::<TerminalStop>(&id).unwrap();
    stop(&mut first);

    let (_second, mut conn) = serve(&scratch);
    let previous = conn
        .call::<RestoreTake>(&Empty {})
        .unwrap()
        .previous
        .unwrap();
    let again = conn
        .call::<TerminalStart>(&StartParams {
            replay: Some(previous.terminals[0].id.clone()),
            ..sh("echo after; exec sleep 30")
        })
        .unwrap();
    let text = wait_for_text(&mut conn, &again.id, "after");
    assert!(text.contains("ended"), "{text}");
}

#[test]
fn the_list_is_gone_once_the_new_core_has_started_a_terminal() {
    let scratch = Scratch::new();
    let (mut first, mut conn) = serve(&scratch);
    conn.call::<TerminalStart>(&sh("exec sleep 30")).unwrap();
    stop(&mut first);
    let (_second, mut conn) = serve(&scratch);
    conn.call::<TerminalStart>(&sh("exec sleep 30")).unwrap();
    assert!(conn
        .call::<RestoreTake>(&Empty {})
        .unwrap()
        .previous
        .is_none());
}

#[test]
fn a_core_that_ran_nothing_has_nothing_to_hand_out() {
    let scratch = Scratch::new();
    let (mut first, _) = serve(&scratch);
    stop(&mut first);
    let (_second, mut conn) = serve(&scratch);
    assert!(conn
        .call::<RestoreTake>(&Empty {})
        .unwrap()
        .previous
        .is_none());
}
