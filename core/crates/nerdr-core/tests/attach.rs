mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::display::{Colors, DisplaySetParams, Rgb};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{
    DisplaySet, TerminalAttach, TerminalDetach, TerminalGet, TerminalInput, TerminalRead,
    TerminalResize, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::screen::{Screen, ScreenParams};
use nerdr_core_protocol::terminal::{
    AttachParams, IdParams, ReadParams, ResizeParams, Role, StartParams, Terminal,
};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use std::collections::BTreeMap;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

struct Core {
    scratch: Scratch,
    _core: Kill,
    conn: Connection,
}

fn core() -> Core {
    let scratch = Scratch::new();
    let core = Kill(scratch.command().spawn().unwrap());
    let mut conn = scratch.wait_until_listening();
    conn.hello().unwrap();
    Core {
        scratch,
        _core: core,
        conn,
    }
}

impl Core {
    fn another(&self) -> Connection {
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
        labels: BTreeMap::new(),
    })
    .unwrap()
}

fn attach(conn: &mut Connection, id: &str, role: Role) -> Terminal {
    conn.call::<TerminalAttach>(&AttachParams {
        id: id.into(),
        role,
    })
    .unwrap()
}

fn resize(conn: &mut Connection, id: &str, cols: u16, rows: u16) -> Result<Terminal, Error> {
    conn.call::<TerminalResize>(&ResizeParams {
        id: id.into(),
        cols,
        rows,
    })
}

fn size(conn: &mut Connection, id: &str) -> (u16, u16) {
    let t = conn
        .call::<TerminalGet>(&IdParams { id: id.into() })
        .unwrap();
    (t.cols, t.rows)
}

fn type_text(conn: &mut Connection, id: &str, text: &str) {
    conn.call::<TerminalInput>(&InputParams {
        id: id.into(),
        events: vec![InputEvent::Text { text: text.into() }],
    })
    .unwrap();
}

fn read(conn: &mut Connection, id: &str) -> String {
    conn.call::<TerminalRead>(&ReadParams {
        id: id.into(),
        lines: None,
    })
    .unwrap()
    .text
}

fn next_screen(conn: &mut Connection) -> ScreenParams {
    let n = conn.notification().unwrap();
    assert_eq!(n.method, "terminal.screen");
    serde_json::from_value(n.params).unwrap()
}

/// What a client sees, trimmed the way `terminal.read` is compared in the screen tests.
fn screen_text(screen: &Screen) -> String {
    let lines: Vec<String> = screen
        .rows
        .iter()
        .map(|r| {
            r.runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect();
    lines.join("\n").trim_end().to_string()
}

fn trimmed(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().to_string()
}

fn wait_for_text(conn: &mut Connection, id: &str, wanted: &str) {
    let end = Instant::now() + Duration::from_secs(5);
    while !read(conn, id).contains(wanted) {
        assert!(Instant::now() < end, "never saw {wanted:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn attach_gives_the_reply_then_a_full_screen_then_changes() {
    let mut c = core();
    let t = start(&mut c.conn, "echo one; read x; echo two; sleep 30");
    wait_for_text(&mut c.conn, &t.id, "one");
    assert_eq!(attach(&mut c.conn, &t.id, Role::Control).id, t.id);

    let mut screen = Screen::default();
    let first = next_screen(&mut c.conn);
    assert!(first.full);
    assert_eq!(first.id, t.id);
    screen.apply(first);
    assert_eq!(screen_text(&screen), "one");

    type_text(&mut c.conn, &t.id, "\n");
    while !screen_text(&screen).contains("two") {
        let update = next_screen(&mut c.conn);
        assert!(!update.full);
        screen.apply(update);
    }
    assert_eq!(screen_text(&screen), trimmed(&read(&mut c.conn, &t.id)));
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn a_flood_ends_in_a_screen_equal_to_read_with_fewer_notifications_than_lines() {
    let mut c = core();
    let t = start(&mut c.conn, "read x; seq 1 3000; sleep 30");
    attach(&mut c.conn, &t.id, Role::Control);
    let mut screen = Screen::default();
    screen.apply(next_screen(&mut c.conn));
    type_text(&mut c.conn, &t.id, "\n");
    wait_for_text(&mut c.conn, &t.id, "3000");

    let expected = trimmed(&read(&mut c.conn, &t.id));
    let mut count = 0;
    while screen_text(&screen) != expected {
        screen.apply(next_screen(&mut c.conn));
        count += 1;
    }
    assert!(count < 1000, "{count} notifications");
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn a_second_viewer_gets_a_full_screen_of_a_quiet_terminal() {
    let mut c = core();
    let t = start(&mut c.conn, "echo quiet; sleep 30");
    wait_for_text(&mut c.conn, &t.id, "quiet");
    attach(&mut c.conn, &t.id, Role::Observe);
    next_screen(&mut c.conn);

    let mut other = c.another();
    attach(&mut other, &t.id, Role::Observe);
    let update = next_screen(&mut other);
    assert!(update.full);
    let mut screen = Screen::default();
    screen.apply(update);
    assert_eq!(screen_text(&screen), "quiet");
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn detach_stops_the_screens_and_a_new_attach_starts_with_a_full_one() {
    let mut c = core();
    let t = start(&mut c.conn, "read x; echo after; sleep 30");
    attach(&mut c.conn, &t.id, Role::Control);
    next_screen(&mut c.conn);
    c.conn
        .call::<TerminalDetach>(&IdParams { id: t.id.clone() })
        .unwrap();
    type_text(&mut c.conn, &t.id, "\n");
    wait_for_text(&mut c.conn, &t.id, "after");
    attach(&mut c.conn, &t.id, Role::Control);
    assert!(next_screen(&mut c.conn).full);
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

fn assert_full_quiet_screen(conn: &mut Connection, id: &str, text: &str) {
    let update = next_screen(conn);
    assert!(update.full);
    assert_eq!(update.id, id);
    let mut screen = Screen::default();
    screen.apply(update);
    assert_eq!(screen_text(&screen), text);
}

fn detach(conn: &mut Connection, id: &str) {
    conn.call::<TerminalDetach>(&IdParams { id: id.into() })
        .unwrap();
}

#[test]
fn attach_again_after_detach_on_the_same_connection_gives_a_full_screen_of_a_quiet_terminal() {
    let mut c = core();
    let t = start(&mut c.conn, "echo quiet; sleep 30");
    wait_for_text(&mut c.conn, &t.id, "quiet");
    for _ in 0..3 {
        attach(&mut c.conn, &t.id, Role::Control);
        assert_full_quiet_screen(&mut c.conn, &t.id, "quiet");
        detach(&mut c.conn, &t.id);
    }
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn attach_again_after_detach_with_another_viewer_staying() {
    let mut c = core();
    let t = start(&mut c.conn, "echo quiet; sleep 30");
    wait_for_text(&mut c.conn, &t.id, "quiet");
    let mut other = c.another();
    attach(&mut other, &t.id, Role::Observe);
    next_screen(&mut other);
    for _ in 0..3 {
        attach(&mut c.conn, &t.id, Role::Control);
        assert_full_quiet_screen(&mut c.conn, &t.id, "quiet");
        detach(&mut c.conn, &t.id);
    }
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn switching_between_two_terminals_on_one_connection_gives_a_full_screen_each_time() {
    let mut c = core();
    let a = start(&mut c.conn, "echo aaa; sleep 30");
    let b = start(&mut c.conn, "echo bbb; sleep 30");
    wait_for_text(&mut c.conn, &a.id, "aaa");
    wait_for_text(&mut c.conn, &b.id, "bbb");
    for _ in 0..3 {
        attach(&mut c.conn, &a.id, Role::Control);
        assert_full_quiet_screen(&mut c.conn, &a.id, "aaa");
        detach(&mut c.conn, &a.id);
        attach(&mut c.conn, &b.id, Role::Control);
        assert_full_quiet_screen(&mut c.conn, &b.id, "bbb");
        detach(&mut c.conn, &b.id);
    }
    c.conn.call::<TerminalStop>(&IdParams { id: a.id }).unwrap();
    c.conn.call::<TerminalStop>(&IdParams { id: b.id }).unwrap();
}

#[test]
fn detaching_a_terminal_that_was_never_attached_is_not_an_error() {
    let mut c = core();
    let t = start(&mut c.conn, "sleep 30");
    c.conn
        .call::<TerminalDetach>(&IdParams { id: t.id.clone() })
        .unwrap();
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn observe_resize_is_refused_and_the_size_stays() {
    let mut c = core();
    let t = start(&mut c.conn, "sleep 30");
    attach(&mut c.conn, &t.id, Role::Observe);
    let Err(Error::Rpc(e)) = resize(&mut c.conn, &t.id, 100, 30) else {
        panic!("expected an error");
    };
    assert_eq!(e.data.kind, ErrorKind::NotControl);
    assert_eq!(size(&mut c.conn, &t.id), (t.cols, t.rows));
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn resize_without_attach_is_refused() {
    let mut c = core();
    let t = start(&mut c.conn, "sleep 30");
    let Err(Error::Rpc(e)) = resize(&mut c.conn, &t.id, 100, 30) else {
        panic!("expected an error");
    };
    assert_eq!(e.data.kind, ErrorKind::NotControl);
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn the_size_stays_when_the_last_client_disconnects() {
    let mut c = core();
    let t = start(&mut c.conn, "sleep 30");
    let mut other = c.another();
    attach(&mut other, &t.id, Role::Control);
    assert_eq!(resize(&mut other, &t.id, 100, 30).unwrap().cols, 100);
    drop(other);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(size(&mut c.conn, &t.id), (100, 30));
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn typing_moves_the_lead_and_the_size_with_it() {
    let mut c = core();
    let t = start(&mut c.conn, "sleep 30");
    let mut b = c.another();
    attach(&mut c.conn, &t.id, Role::Control);
    attach(&mut b, &t.id, Role::Control);

    assert_eq!(resize(&mut c.conn, &t.id, 100, 30).unwrap().cols, 100);
    assert_eq!(resize(&mut b, &t.id, 60, 20).unwrap().cols, 100);
    assert_eq!(size(&mut c.conn, &t.id), (100, 30));

    type_text(&mut b, &t.id, "x");
    assert_eq!(size(&mut c.conn, &t.id), (60, 20));
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn a_new_leader_has_its_size_before_the_key_that_gave_it_the_lead() {
    let mut c = core();
    let t = start(&mut c.conn, "read x; stty size; sleep 30");
    let mut b = c.another();
    attach(&mut c.conn, &t.id, Role::Control);
    attach(&mut b, &t.id, Role::Control);
    resize(&mut c.conn, &t.id, 100, 30).unwrap();
    resize(&mut b, &t.id, 60, 20).unwrap();
    type_text(&mut b, &t.id, "\n");
    wait_for_text(&mut c.conn, &t.id, "20 60");
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn input_from_an_observer_is_accepted_and_does_not_move_the_lead() {
    let mut c = core();
    let t = start(&mut c.conn, "read x; echo got-$x; sleep 30");
    let mut b = c.another();
    attach(&mut c.conn, &t.id, Role::Control);
    attach(&mut b, &t.id, Role::Observe);
    resize(&mut c.conn, &t.id, 100, 30).unwrap();
    type_text(&mut b, &t.id, "hi\n");
    wait_for_text(&mut c.conn, &t.id, "got-hi");
    assert_eq!(size(&mut c.conn, &t.id), (100, 30));
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

fn display(background: u8) -> DisplaySetParams {
    let c = Rgb {
        r: background,
        g: background,
        b: background,
    };
    DisplaySetParams {
        colors: Colors {
            foreground: Some(Rgb { r: 0, g: 0, b: 0 }),
            background: Some(c),
            ..Colors::default()
        },
        cell_px: None,
    }
}

#[test]
fn a_terminal_uses_the_display_of_its_leading_control_viewer() {
    let mut c = core();
    let flag = c.scratch.state().join("go");
    let script = format!(
        r#"while [ ! -e {flag} ]; do sleep 0.05; done; stty raw -echo; printf '\033]11;?\007'; printf 'got=%s\n' "$(dd bs=1 count=24 2>/dev/null | od -An -c | tr -d ' \n')""#,
        flag = flag.display()
    );
    let t = start(&mut c.conn, &script);
    let mut other = c.another();
    attach(&mut c.conn, &t.id, Role::Control);
    c.conn.call::<DisplaySet>(&display(255)).unwrap();
    other.call::<DisplaySet>(&display(0)).unwrap();
    std::fs::write(&flag, "").unwrap();
    wait_for_text(&mut c.conn, &t.id, "rgb:ffff/ffff/ffff");
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}

#[test]
fn a_client_that_stops_reading_holds_up_nothing_and_catches_up() {
    let mut c = core();
    let script = r#"L=$(printf '%0900d' 0); read x; i=0; while [ $i -lt 20 ]; do n=0; while [ $n -lt 60 ]; do printf '%s %s\n' "$i-$n" "$L"; n=$((n+1)); done; i=$((i+1)); sleep 0.05; done; echo finished-all; sleep 30"#;
    let t = c
        .conn
        .call::<TerminalStart>(&StartParams {
            command: vec!["sh".into(), "-c".into(), script.into()],
            cwd: "/tmp".into(),
            cols: Some(1000),
            rows: Some(50),
            labels: BTreeMap::new(),
        })
        .unwrap();

    let stream = UnixStream::connect(c.scratch.socket()).unwrap();
    let small: libc::c_int = 1024;
    let r = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_RCVBUF,
            &small as *const _ as *const libc::c_void,
            std::mem::size_of_val(&small) as libc::socklen_t,
        )
    };
    assert_eq!(r, 0);
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut slow = Connection::new(stream).unwrap();
    slow.hello().unwrap();
    attach(&mut slow, &t.id, Role::Observe);
    let mut slow_screen = Screen::default();
    slow_screen.apply(next_screen(&mut slow));

    let mut fast = c.another();
    attach(&mut fast, &t.id, Role::Observe);
    let mut fast_screen = Screen::default();
    fast_screen.apply(next_screen(&mut fast));
    let follower = std::thread::spawn(move || {
        let mut count = 0;
        while !screen_text(&fast_screen).contains("finished-all") {
            fast_screen.apply(next_screen(&mut fast));
            count += 1;
        }
        (fast_screen, count)
    });

    type_text(&mut c.conn, &t.id, "\n");
    wait_for_text(&mut c.conn, &t.id, "finished-all");
    let expected = trimmed(&read(&mut c.conn, &t.id));
    let (fast_screen, fast_count) = follower.join().unwrap();
    assert_eq!(screen_text(&fast_screen), expected);

    let mut slow_count = 0;
    while screen_text(&slow_screen) != expected {
        slow_screen.apply(next_screen(&mut slow));
        slow_count += 1;
    }
    assert!(
        slow_count < fast_count,
        "slow {slow_count}, fast {fast_count}"
    );
    c.conn.call::<TerminalStop>(&IdParams { id: t.id }).unwrap();
}
