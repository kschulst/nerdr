mod common;

use common::{core, start};
use nerdr_core_protocol::methods::{TerminalRead, TerminalScrollback, TerminalStart};
use nerdr_core_protocol::screen::{Row, ScrollbackParams};
use nerdr_core_protocol::terminal::{ReadParams, StartParams};
use nerdr_core_protocol::{Error, ErrorKind};
use std::time::{Duration, Instant};

fn text(row: &Row) -> String {
    row.runs.iter().map(|r| r.text.as_str()).collect()
}

#[test]
fn history_in_pages_is_what_terminal_read_gives() {
    let mut c = core();
    let terminal = c
        .conn
        .call::<TerminalStart>(&StartParams {
            command: vec!["sh".into(), "-c".into(), "seq 0 299; sleep 5".into()],
            cwd: "/tmp".into(),
            cols: Some(40),
            rows: Some(10),
            ..Default::default()
        })
        .unwrap();
    let id = terminal.id;

    let read = |conn: &mut nerdr_core_protocol::Connection| {
        conn.call::<TerminalRead>(&ReadParams {
            id: id.clone(),
            lines: Some(1000),
        })
        .unwrap()
        .text
    };
    let end = Instant::now() + Duration::from_secs(5);
    while !read(&mut c.conn).contains("299") {
        assert!(Instant::now() < end, "seq never finished");
        std::thread::sleep(Duration::from_millis(20));
    }

    let mut rows = Vec::new();
    let mut from = 0;
    loop {
        let page = c
            .conn
            .call::<TerminalScrollback>(&ScrollbackParams {
                id: id.clone(),
                from,
                count: 37,
            })
            .unwrap();
        if page.rows.is_empty() {
            break;
        }
        from = page.from + page.rows.len() as u64;
        rows.extend(page.rows);
    }
    let history: Vec<String> = rows.iter().map(text).collect();
    let all = read(&mut c.conn);
    let read_lines: Vec<&str> = all.lines().collect();
    assert_eq!(history, read_lines[..history.len()]);
    assert_eq!(history.first().map(String::as_str), Some("0"));
}

#[test]
fn more_than_a_thousand_rows_is_invalid() {
    let mut c = core();
    let id = start(&mut c.conn, "sleep 5").id;
    let too_many = |id: &str, count| ScrollbackParams {
        id: id.into(),
        from: 0,
        count,
    };
    match c.conn.call::<TerminalScrollback>(&too_many(&id, 1001)) {
        Err(Error::Rpc(e)) => assert_eq!(e.data.kind, ErrorKind::Invalid),
        other => panic!("{other:?}"),
    }
    match c.conn.call::<TerminalScrollback>(&too_many("t99", 1)) {
        Err(Error::Rpc(e)) => assert_eq!(e.data.kind, ErrorKind::NotFound),
        other => panic!("{other:?}"),
    }
}
