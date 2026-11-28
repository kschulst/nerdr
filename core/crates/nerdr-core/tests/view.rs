mod common;

use common::{Kill, Scratch, BIN};
use nerdr_core::screen::diff;
use nerdr_core::terminal::display::Display;
use nerdr_core::terminal::vt::Vt;
use nerdr_core::view::paint;
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{
    TerminalAttach, TerminalInput, TerminalRead, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::screen::{Row, Screen, ScreenParams};
use nerdr_core_protocol::terminal::{AttachParams, IdParams, ReadParams, Role, StartParams};
use nerdr_core_protocol::Connection;
use std::collections::BTreeMap;
use std::io::Read;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const COLS: u16 = 100;
const ROWS: u16 = 30;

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

fn start(conn: &mut Connection, command: &[&str]) -> String {
    conn.call::<TerminalStart>(&StartParams {
        command: command.iter().map(|s| s.to_string()).collect(),
        cwd: "/tmp".into(),
        cols: Some(COLS),
        rows: Some(ROWS),
        labels: BTreeMap::new(),
    })
    .unwrap()
    .id
}

fn read(conn: &mut Connection, id: &str) -> String {
    conn.call::<TerminalRead>(&ReadParams {
        id: id.into(),
        lines: None,
    })
    .unwrap()
    .text
}

fn trimmed(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().to_string()
}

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

fn unwrapped(screen: &Screen) -> Vec<Row> {
    screen
        .rows
        .iter()
        .map(|r| Row {
            wrapped: false,
            ..r.clone()
        })
        .collect()
}

fn wait_for_text(conn: &mut Connection, id: &str, wanted: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !read(conn, id).contains(wanted) {
        assert!(Instant::now() < end, "never saw {wanted:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn host_screen(vt: &mut Vt) -> Screen {
    let frame = vt.frame(Instant::now());
    let mut screen = Screen::default();
    screen.apply(diff("host", None, &frame).unwrap());
    screen
}

/// Attaches before the program starts, follows every screen the core sends, and checks that
/// both the client's screen and a host that was painted from it read like `terminal.read`.
fn shows_like_read(command: &[&str], wait_for: &str, release: bool) -> Screen {
    let mut c = core();
    let id = start(&mut c.conn, command);
    let mut viewer = c.scratch.connect().unwrap();
    viewer.hello().unwrap();
    viewer
        .call::<TerminalAttach>(&AttachParams {
            id: id.clone(),
            role: Role::Observe,
        })
        .unwrap();
    let mut screen = Screen::default();
    let apply = |viewer: &mut Connection, screen: &mut Screen| {
        let n = viewer.notification().unwrap();
        assert_eq!(n.method, "terminal.screen");
        screen.apply(serde_json::from_value::<ScreenParams>(n.params).unwrap());
    };
    apply(&mut viewer, &mut screen);
    if release {
        c.conn
            .call::<TerminalInput>(&InputParams {
                id: id.clone(),
                events: vec![InputEvent::Text { text: "\n".into() }],
            })
            .unwrap();
    }
    wait_for_text(&mut c.conn, &id, wait_for);
    let expected = trimmed(&read(&mut c.conn, &id));
    while screen_text(&screen) != expected {
        apply(&mut viewer, &mut screen);
    }

    let mut host = Vt::new(COLS, ROWS, &Display::default());
    host.feed(paint(&screen, None, (COLS, ROWS)).as_bytes());
    let shown = host_screen(&mut host);
    assert_eq!(trimmed(&host.text(None)), expected);
    assert_eq!(unwrapped(&shown), unwrapped(&screen));
    assert_eq!(shown.cursor, screen.cursor);
    c.conn.call::<TerminalStop>(&IdParams { id }).unwrap();
    screen
}

fn has_color(screen: &Screen) -> bool {
    screen
        .rows
        .iter()
        .flat_map(|r| &r.runs)
        .any(|run| run.style.fg.is_some())
}

#[test]
fn the_client_shows_ls_color_like_terminal_read() {
    let script = "{ ls --color=always /usr/bin || CLICOLOR_FORCE=1 ls -G /usr/bin; } 2>/dev/null | head -100; echo listed; sleep 30";
    let screen = shows_like_read(&["sh", "-c", script], "listed", false);
    assert!(has_color(&screen));
}

#[test]
fn the_client_shows_vim_like_terminal_read() {
    let dir = std::env::temp_dir().join(format!("nct-vim-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("demo.sh");
    let body: String = (0..80)
        .map(|n| format!("# comment {n}\nif [ -n \"$HOME\" ]; then echo \"line {n}\"; fi\n"))
        .collect();
    std::fs::write(&file, body).unwrap();
    let file = file.to_str().unwrap();
    let screen = shows_like_read(
        &["vim", "-u", "NONE", "-N", "-c", "syntax on", file],
        "comment 1",
        false,
    );
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(has_color(&screen));
}

#[test]
fn the_client_shows_a_flood_like_terminal_read() {
    shows_like_read(&["sh", "-c", "read x; seq 1 3000; sleep 30"], "3000", true);
}

#[test]
fn view_draws_and_restores_the_host_on_sigterm() {
    let mut c = core();
    let id = start(&mut c.conn, &["sh", "-c", "echo shown-by-view; sleep 30"]);
    wait_for_text(&mut c.conn, &id, "shown-by-view");

    let mut child = std::process::Command::new(BIN)
        .args(["view", &id])
        .env("NERDR_CORE_SOCKET", c.scratch.socket())
        .env("NERDR_CORE_SESSION", &c.scratch.session)
        .env("XDG_STATE_HOME", c.scratch.state())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                return;
            }
        }
    });

    let mut host = Vt::new(COLS, ROWS, &Display::default());
    let mut output = Vec::new();
    let end = Instant::now() + Duration::from_secs(5);
    while !host.text(None).contains("shown-by-view") {
        assert!(Instant::now() < end, "the view never drew the terminal");
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(100)) {
            host.feed(&chunk);
            output.extend(chunk);
        }
    }
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let status = child.wait().unwrap();
    output.extend(rx.iter().flatten());
    assert_eq!(status.code(), Some(0));
    assert!(output.starts_with(b"\x1b[?1049h"));
    assert!(output.ends_with(b"\x1b[?1049l"));
    c.conn.call::<TerminalStop>(&IdParams { id }).unwrap();
}
