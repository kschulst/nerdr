mod common;

use common::{core, kind, read, start, wait_for_text, BIN};
use nerdr_core_protocol::methods::{CoreUpgrade, SessionList, TerminalGet, TerminalStart};
use nerdr_core_protocol::restore::UpgradeParams;
use nerdr_core_protocol::terminal::{IdParams, StartParams};
use nerdr_core_protocol::{methods::Empty, Error, ErrorKind};

const COUNT_TO: u32 = 80;

/// Taller than the count, since `terminal.read` gives the screen and not the history.
fn counting(script: String) -> StartParams {
    StartParams {
        command: vec!["sh".into(), "-c".into(), script],
        cwd: "/tmp".into(),
        cols: Some(80),
        rows: Some(120),
        ..Default::default()
    }
}

fn counter() -> String {
    format!("i=0; while [ $i -le {COUNT_TO} ]; do echo \"n $i\"; i=$((i+1)); sleep 0.02; done; exec sleep 30")
}

fn numbers(text: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("n ")?.parse().ok())
        .collect()
}

#[test]
fn the_programs_go_on_in_the_new_core_with_their_screen() {
    let mut c = core();
    let counting = c
        .conn
        .call::<TerminalStart>(&StartParams {
            session_name: Some("api".into()),
            ..counting(counter())
        })
        .unwrap();
    let alt = start(
        &mut c.conn,
        r"printf 'main\n\033[?1049halt\n'; exec sleep 30",
    );
    wait_for_text(&mut c.conn, &counting.id, "n 10");
    wait_for_text(&mut c.conn, &alt.id, "alt");

    let upgrade = c
        .conn
        .call::<CoreUpgrade>(&UpgradeParams { binary: BIN.into() });
    assert!(
        matches!(upgrade, Err(Error::Closed | Error::Io(_))),
        "{upgrade:?}"
    );
    assert!(
        c.server.0.try_wait().unwrap().is_none(),
        "the process ended"
    );

    let mut conn = c.scratch.wait_until_listening();
    conn.hello().unwrap();
    let log = std::fs::read_to_string(c.scratch.log()).unwrap();
    assert!(
        log.contains(&format!("session {}, taking over", c.scratch.session)),
        "{log}"
    );
    let after = conn
        .call::<TerminalGet>(&IdParams {
            id: counting.id.clone(),
        })
        .unwrap();
    assert_eq!((after.pid, &after.exit), (counting.pid, &None));
    assert_eq!(after.session, counting.session);
    let sessions = conn.call::<SessionList>(&Empty {}).unwrap().sessions;
    assert!(sessions.iter().any(|s| s.name == "api"), "{sessions:?}");

    let text = wait_for_text(&mut conn, &counting.id, &format!("n {COUNT_TO}"));
    assert_eq!(numbers(&text), (0..=COUNT_TO).collect::<Vec<_>>(), "{text}");
    let alt_text = read(&mut conn, &alt.id);
    assert!(
        alt_text.contains("alt") && !alt_text.contains("main"),
        "{alt_text:?}"
    );

    let next = start(&mut conn, "echo new; exec sleep 30");
    assert_eq!(next.id, "t3");
}

#[test]
fn a_binary_that_cannot_run_leaves_the_core_as_it_was() {
    let mut c = core();
    let counting = c.conn.call::<TerminalStart>(&counting(counter())).unwrap();
    wait_for_text(&mut c.conn, &counting.id, "n 5");
    let upgrade = c.conn.call::<CoreUpgrade>(&UpgradeParams {
        binary: "/nonexistent/nerdr-core".into(),
    });
    assert_eq!(kind(upgrade.unwrap_err()), ErrorKind::Invalid);
    let text = wait_for_text(&mut c.conn, &counting.id, &format!("n {COUNT_TO}"));
    assert_eq!(numbers(&text), (0..=COUNT_TO).collect::<Vec<_>>(), "{text}");
}
