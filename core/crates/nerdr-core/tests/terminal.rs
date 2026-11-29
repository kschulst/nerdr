mod common;

use common::{Kill, Scratch};
use nerdr_core_protocol::display::{Colors, DisplaySetParams, Rgb};
use nerdr_core_protocol::input::{InputEvent, InputParams, Key, KeyAction, KeyEvent, Mod};
use nerdr_core_protocol::methods::{
    DisplaySet, Empty, TerminalAttach, TerminalGet, TerminalInput, TerminalList, TerminalRead,
    TerminalResize, TerminalStart, TerminalStop,
};
use nerdr_core_protocol::terminal::{
    AttachParams, IdParams, ReadParams, ResizeParams, Role, StartParams, Terminal,
};
use nerdr_core_protocol::{Connection, Error, ErrorKind};
use std::time::{Duration, Instant};

struct Core {
    scratch: Scratch,
    _core: Kill,
    conn: Connection,
}

fn core() -> Core {
    core_with(|c| c)
}

fn core_with(configure: impl FnOnce(std::process::Command) -> std::process::Command) -> Core {
    let scratch = Scratch::new();
    let core = Kill(configure(scratch.command()).spawn().unwrap());
    let mut conn = scratch.wait_until_listening();
    conn.hello().unwrap();
    Core {
        scratch,
        _core: core,
        conn,
    }
}

fn params(command: &[&str]) -> StartParams {
    StartParams {
        command: command.iter().map(|s| s.to_string()).collect(),
        cwd: "/tmp".into(),
        cols: None,
        rows: None,
        ..Default::default()
    }
}

fn kind(error: Error) -> ErrorKind {
    match error {
        Error::Rpc(e) => e.data.kind,
        other => panic!("expected an RPC error, got {other}"),
    }
}

impl Core {
    fn start(&mut self, command: &[&str]) -> Terminal {
        self.conn.call::<TerminalStart>(&params(command)).unwrap()
    }

    fn get(&mut self, id: &str) -> Terminal {
        self.conn
            .call::<TerminalGet>(&IdParams { id: id.into() })
            .unwrap()
    }

    fn read(&mut self, id: &str) -> String {
        let p = ReadParams {
            id: id.into(),
            lines: None,
        };
        self.conn.call::<TerminalRead>(&p).unwrap().text
    }

    fn wait_for_text(&mut self, id: &str, wanted: &str) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let text = self.read(id);
            if text.contains(wanted) {
                return text;
            }
            assert!(
                Instant::now() < end,
                "never saw {wanted:?}; screen was {text:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn wait_for_exit(&mut self, id: &str) -> Terminal {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let t = self.get(id);
            if t.exit.is_some() {
                return t;
            }
            assert!(Instant::now() < end, "{id} never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn stop(&mut self, id: &str) -> Terminal {
        self.conn
            .call::<TerminalStop>(&IdParams { id: id.into() })
            .unwrap()
    }
}

fn background_pid(text: &str) -> i32 {
    text.split("bg=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn wait_dead(pid: i32) {
    let end = Instant::now() + Duration::from_secs(5);
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(Instant::now() < end, "pid {pid} is still alive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_shell_shows_its_prompt_without_any_input() {
    let mut c = core();
    let t = c.start(&["env", "PS1=ready> ", "sh", "-i"]);
    c.wait_for_text(&t.id, "ready>");
    c.stop(&t.id);
}

#[test]
fn a_program_asking_for_device_attributes_gets_an_answer_with_no_client_attached() {
    let mut c = core();
    let t = c.start(&[
        "sh",
        "-c",
        r#"stty raw -echo; printf '\033[c'; r=$(dd bs=1 count=3 2>/dev/null); case $r in *'[?'*) exit 7;; esac; exit 1"#,
    ]);
    let t = c.wait_for_exit(&t.id);
    assert_eq!(t.exit.unwrap().code, Some(7));
}

#[test]
fn the_exit_code_stays_in_the_list_until_the_terminal_is_stopped() {
    let mut c = core();
    let t = c.start(&["sh", "-c", "echo bye; exit 4"]);
    let exited = c.wait_for_exit(&t.id);
    assert_eq!(
        exited.exit.as_ref().map(|e| (e.code, e.signal)),
        Some((Some(4), None))
    );
    assert!(c.read(&t.id).contains("bye"));
    assert_eq!(
        c.conn
            .call::<TerminalList>(&Empty {})
            .unwrap()
            .terminals
            .len(),
        1
    );

    let stopped = c.stop(&t.id);
    assert_eq!(stopped.exit.unwrap().code, Some(4));
    assert!(c
        .conn
        .call::<TerminalList>(&Empty {})
        .unwrap()
        .terminals
        .is_empty());
}

#[test]
fn a_signal_is_reported() {
    let mut c = core();
    let t = c.start(&["sh", "-c", "kill -TERM $$"]);
    let exit = c.wait_for_exit(&t.id).exit.unwrap();
    assert_eq!((exit.code, exit.signal), (None, Some(15)));
}

#[test]
fn exit_is_reported_while_a_background_process_holds_the_pty() {
    let mut c = core();
    let t = c.start(&[
        "sh",
        "-c",
        r#"(trap "" HUP; sleep 30) & echo bg=$!; exit 4"#,
    ]);
    assert_eq!(c.wait_for_exit(&t.id).exit.unwrap().code, Some(4));
    let bg = background_pid(&c.read(&t.id));
    c.stop(&t.id);
    unsafe { libc::kill(bg, libc::SIGKILL) };
    wait_dead(bg);
}

#[test]
fn stop_ends_the_process_group() {
    let mut c = core();
    let t = c.start(&["sh", "-c", "sleep 30 & echo bg=$!; wait"]);
    let bg = background_pid(&c.wait_for_text(&t.id, "bg="));

    let mut other = c.scratch.connect().unwrap();
    other.hello().unwrap();
    let id = t.id.clone();
    let second = std::thread::spawn(move || other.call::<TerminalStop>(&IdParams { id }));
    let first = c.conn.call::<TerminalStop>(&IdParams { id: t.id.clone() });
    let second = second.join().unwrap();
    assert!(
        first.is_ok() || second.is_ok(),
        "at least one stop must see the terminal go away: {first:?} {second:?}"
    );
    assert!(c
        .conn
        .call::<TerminalList>(&Empty {})
        .unwrap()
        .terminals
        .is_empty());
    wait_dead(bg);
}

#[test]
fn the_environment_is_cleaned_and_extended() {
    let mut c = core_with(|mut cmd| {
        cmd.env("CLAUDECODE", "1").env("TMUX", "x");
        cmd
    });
    let t = c.start(&[
        "sh",
        "-c",
        "env | grep -E '^(TERM|COLORTERM|NERDR_CORE_[A-Z]*|CLAUDECODE|TMUX)='",
    ]);
    let text = c.wait_for_text(&t.id, "NERDR_CORE_SOCKET=");
    for wanted in [
        "TERM=xterm-256color".to_string(),
        "COLORTERM=truecolor".to_string(),
        format!("NERDR_CORE_TERMINAL={}", t.id),
        format!("NERDR_CORE_SOCKET={}", c.scratch.socket().display()),
    ] {
        assert!(text.contains(&wanted), "{wanted} missing from {text}");
    }
    for unwanted in ["CLAUDECODE=", "TMUX=", "NERDR_CORE_SESSION="] {
        assert!(!text.contains(unwanted), "{unwanted} leaked into {text}");
    }
}

#[test]
fn a_clients_environment_replaces_the_cores_and_is_cleaned_the_same_way() {
    let mut c = core_with(|mut cmd| {
        cmd.env("FROM_CORE", "1");
        cmd
    });
    let mut p = params(&[
        "sh",
        "-c",
        "env | grep -E '^(FROM_[A-Z]*|TERM|TMUX|CLAUDECODE|NERDR_CORE_[A-Z]*)='",
    ]);
    p.env = Some(
        [
            ("PATH", "/usr/bin:/bin"),
            ("FROM_CLIENT", "yes"),
            ("TERM", "dumb"),
            ("TMUX", "x"),
            ("CLAUDECODE", "1"),
            ("NERDR_CORE_SOCKET", "/elsewhere"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into(),
    );
    let t = c.conn.call::<TerminalStart>(&p).unwrap();
    let text = c.wait_for_text(&t.id, "NERDR_CORE_SOCKET=");
    for wanted in [
        "FROM_CLIENT=yes".to_string(),
        "TERM=xterm-256color".to_string(),
        format!("NERDR_CORE_SOCKET={}", c.scratch.socket().display()),
    ] {
        assert!(text.contains(&wanted), "{wanted} missing from {text}");
    }
    for unwanted in ["FROM_CORE=", "TMUX=", "CLAUDECODE=", "/elsewhere"] {
        assert!(!text.contains(unwanted), "{unwanted} leaked into {text}");
    }

    let mut bad = params(&["true"]);
    bad.env = Some([("A=B".to_string(), "x".to_string())].into());
    let err = c.conn.call::<TerminalStart>(&bad).unwrap_err();
    assert_eq!(kind(err), ErrorKind::Invalid);
}

#[test]
fn the_size_comes_from_the_client_then_from_the_last_terminal() {
    let mut c = core();
    let mut p = params(&["sh", "-c", "stty size"]);
    p.cols = Some(100);
    p.rows = Some(30);
    let first = c.conn.call::<TerminalStart>(&p).unwrap();
    assert_eq!((first.cols, first.rows), (100, 30));
    c.wait_for_text(&first.id, "30 100");

    let second = c.start(&["sh", "-c", "stty size"]);
    assert_eq!((second.cols, second.rows), (100, 30));
    c.wait_for_text(&second.id, "30 100");
}

#[test]
fn terminals_are_listed_in_start_order_with_their_labels() {
    let mut c = core();
    let mut p = params(&["sleep", "30"]);
    p.labels.insert("role".into(), "test".into());
    let a = c.conn.call::<TerminalStart>(&p).unwrap();
    let b = c.start(&["sleep", "30"]);
    assert_eq!((a.id.as_str(), b.id.as_str()), ("t1", "t2"));
    let list = c.conn.call::<TerminalList>(&Empty {}).unwrap().terminals;
    assert_eq!(
        list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["t1", "t2"]
    );
    assert_eq!(list[0].labels["role"], "test");
    assert_eq!(list[0].cwd, "/tmp");
    c.stop(&a.id);
    c.stop(&b.id);
}

#[test]
fn bad_requests_get_clear_errors_and_start_nothing() {
    let mut c = core();
    let start = |c: &mut Core, p: StartParams| kind(c.conn.call::<TerminalStart>(&p).unwrap_err());

    assert_eq!(start(&mut c, params(&[])), ErrorKind::Invalid);
    let mut relative = params(&["sh"]);
    relative.cwd = "work".into();
    assert_eq!(start(&mut c, relative), ErrorKind::Invalid);
    let mut missing = params(&["sh"]);
    missing.cwd = "/nonexistent-dir".into();
    assert_eq!(start(&mut c, missing), ErrorKind::Invalid);
    let mut half = params(&["sh"]);
    half.cols = Some(80);
    assert_eq!(start(&mut c, half), ErrorKind::Invalid);
    let err = c
        .conn
        .call::<TerminalStart>(&params(&["no-such-program-here"]))
        .unwrap_err();
    assert_eq!(kind(err), ErrorKind::Invalid);

    for id in ["t9", "nonsense"] {
        let ids = IdParams { id: id.into() };
        assert_eq!(
            kind(c.conn.call::<TerminalGet>(&ids).unwrap_err()),
            ErrorKind::NotFound
        );
        assert_eq!(
            kind(c.conn.call::<TerminalStop>(&ids).unwrap_err()),
            ErrorKind::NotFound
        );
        let read = ReadParams {
            id: id.into(),
            lines: None,
        };
        assert_eq!(
            kind(c.conn.call::<TerminalRead>(&read).unwrap_err()),
            ErrorKind::NotFound
        );
    }
    assert!(c
        .conn
        .call::<TerminalList>(&Empty {})
        .unwrap()
        .terminals
        .is_empty());
}

#[test]
fn read_returns_the_last_lines_of_history() {
    let mut c = core();
    let t = c.start(&[
        "sh",
        "-c",
        "i=1; while [ $i -le 40 ]; do echo line $i; i=$((i+1)); done",
    ]);
    c.wait_for_exit(&t.id);
    let p = ReadParams {
        id: t.id.clone(),
        lines: Some(3),
    };
    let text = c.conn.call::<TerminalRead>(&p).unwrap().text;
    assert_eq!(text, "line 38\nline 39\nline 40");
}

fn wait_for_core_exit(core: &mut Core) -> std::process::ExitStatus {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = core._core.0.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < end, "the core never exited");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stop_signals_stop_the_terminals(signal: i32, name: &str) {
    let mut c = core();
    let t = c.start(&["sh", "-c", r#"trap "" HUP; echo bg=$$; exec sleep 30"#]);
    let pid = background_pid(&c.wait_for_text(&t.id, "bg="));
    unsafe { libc::kill(c._core.0.id() as i32, signal) };
    assert!(wait_for_core_exit(&mut c).success());
    wait_dead(pid);
    assert!(!c.scratch.socket().exists());
    let log = std::fs::read_to_string(c.scratch.log()).unwrap();
    assert!(
        log.contains("got signal"),
        "{name} is not in the log: {log}"
    );
    assert!(log.contains("stopped"), "{log}");
}

#[test]
fn sigterm_stops_the_terminals_logs_and_removes_the_socket() {
    stop_signals_stop_the_terminals(libc::SIGTERM, "SIGTERM");
}

#[test]
fn sigint_stops_the_terminals_logs_and_removes_the_socket() {
    stop_signals_stop_the_terminals(libc::SIGINT, "SIGINT");
}

#[test]
fn a_terminal_does_not_inherit_the_cores_blocked_signals() {
    let mut c = core();
    let t = c.start(&["sh", "-c", "kill -INT $$; sleep 1; exit 0"]);
    assert_eq!(
        c.wait_for_exit(&t.id).exit.unwrap().signal,
        Some(libc::SIGINT)
    );
}

fn resize(c: &mut Core, id: &str, cols: u16, rows: u16) -> Result<Terminal, Error> {
    c.conn.call::<TerminalAttach>(&AttachParams {
        id: id.into(),
        role: Role::Control,
    })?;
    c.conn.call::<TerminalResize>(&ResizeParams {
        id: id.into(),
        cols,
        rows,
    })
}

#[test]
fn resize_gives_the_program_sigwinch_and_the_new_size() {
    let mut c = core();
    let t = c.start(&[
        "sh",
        "-c",
        r#"trap 'echo size=$(stty size)' WINCH; echo ready; while :; do sleep 0.05; done"#,
    ]);
    c.wait_for_text(&t.id, "ready");
    let resized = resize(&mut c, &t.id, 100, 30).unwrap();
    assert_eq!((resized.cols, resized.rows), (100, 30));
    c.wait_for_text(&t.id, "size=30 100");
    assert_eq!((c.get(&t.id).cols, c.get(&t.id).rows), (100, 30));
    c.stop(&t.id);
}

#[test]
fn a_terminal_started_after_a_resize_gets_that_size_by_default() {
    let mut c = core();
    let t = c.start(&["sleep", "30"]);
    resize(&mut c, &t.id, 120, 40).unwrap();
    let next = c.start(&["sleep", "30"]);
    assert_eq!((next.cols, next.rows), (120, 40));
    c.stop(&t.id);
    c.stop(&next.id);
}

#[test]
fn resize_refuses_bad_sizes_unknown_ids_and_exited_terminals() {
    let mut c = core();
    let t = c.start(&["sleep", "30"]);
    assert_eq!(
        kind(resize(&mut c, &t.id, 0, 24).unwrap_err()),
        ErrorKind::Invalid
    );
    assert_eq!(
        kind(resize(&mut c, &t.id, 80, 60000).unwrap_err()),
        ErrorKind::Invalid
    );
    assert_eq!(
        kind(resize(&mut c, "t99", 80, 24).unwrap_err()),
        ErrorKind::NotFound
    );
    c.stop(&t.id);

    let done = c.start(&["true"]);
    c.wait_for_exit(&done.id);
    assert_eq!(
        kind(resize(&mut c, &done.id, 80, 24).unwrap_err()),
        ErrorKind::Exited
    );
    c.stop(&done.id);
}

fn white_display() -> DisplaySetParams {
    let white = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    DisplaySetParams {
        colors: Colors {
            foreground: Some(Rgb { r: 0, g: 0, b: 0 }),
            background: Some(white),
            ..Colors::default()
        },
        cell_px: None,
    }
}

#[test]
fn display_set_reaches_a_terminal_that_is_already_running() {
    let mut c = core();
    let flag = c.scratch.state().join("display-is-set");
    let script = format!(
        r#"while [ ! -e {flag} ]; do sleep 0.05; done; stty raw -echo; printf '\033]11;?\007'; printf 'got=%s\n' "$(dd bs=1 count=24 2>/dev/null | od -An -c | tr -d ' \n')""#,
        flag = flag.display()
    );
    let t = c.start(&["sh", "-c", &script]);
    c.conn.call::<DisplaySet>(&white_display()).unwrap();
    std::fs::write(&flag, "").unwrap();
    c.wait_for_text(&t.id, "rgb:ffff/ffff/ffff");
    c.stop(&t.id);
}

#[test]
fn a_terminal_started_after_display_set_answers_from_the_start() {
    let mut c = core();
    c.conn.call::<DisplaySet>(&white_display()).unwrap();
    let t = c.start(&[
        "sh",
        "-c",
        r#"stty raw -echo; printf '\033]11;?\007'; printf 'got=%s\n' "$(dd bs=1 count=24 2>/dev/null | od -An -c | tr -d ' \n')""#,
    ]);
    c.wait_for_text(&t.id, "rgb:ffff/ffff/ffff");
    c.stop(&t.id);
}

#[test]
fn display_set_refuses_a_palette_of_more_than_256_colors() {
    let mut c = core();
    let mut display = white_display();
    display.colors.palette = vec![Rgb { r: 0, g: 0, b: 0 }; 257];
    let error = c.conn.call::<DisplaySet>(&display).unwrap_err();
    assert_eq!(kind(error), ErrorKind::Invalid);
}

fn key(key: Key, mods: &[Mod]) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key,
        mods: mods.to_vec(),
        action: KeyAction::Press,
        text: None,
        unshifted: None,
    })
}

impl Core {
    fn input(&mut self, id: &str, events: Vec<InputEvent>) -> Result<Empty, Error> {
        let params = InputParams {
            id: id.into(),
            events,
        };
        self.conn.call::<TerminalInput>(&params)
    }
}

#[test]
fn ctrl_c_kills_the_foreground_program() {
    let mut core = core();
    let id = core.start(&["sh", "-c", "echo ready; sleep 30"]).id;
    core.wait_for_text(&id, "ready");
    core.input(&id, vec![key(Key::KeyC, &[Mod::Ctrl])]).unwrap();
    let t = core.wait_for_exit(&id);
    let exit = t.exit.unwrap();
    assert!(
        exit.signal == Some(libc::SIGINT) || exit.code == Some(130),
        "{exit:?}"
    );
}

#[test]
fn text_and_enter_reach_the_program() {
    let mut core = core();
    let id = core.start(&["sh", "-c", "read l; echo got:$l"]).id;
    let events = vec![
        InputEvent::Text { text: "hei".into() },
        key(Key::Enter, &[]),
    ];
    core.input(&id, events).unwrap();
    core.wait_for_text(&id, "got:hei");
}

#[test]
fn a_refused_paste_gets_its_own_error_and_a_retry_with_allow_unsafe_goes_through() {
    let mut core = core();
    let id = core.start(&["sh", "-c", "read l; echo got:$l"]).id;
    let paste = |allow_unsafe| InputEvent::Paste {
        text: "a\nb".into(),
        allow_unsafe,
    };
    let err = core.input(&id, vec![paste(false)]).unwrap_err();
    assert_eq!(kind(err), ErrorKind::UnsafePaste);
    core.input(&id, vec![paste(true)]).unwrap();
    core.wait_for_text(&id, "got:a");
}

#[test]
fn input_to_an_exited_terminal_is_exited_and_to_an_unknown_one_not_found() {
    let mut core = core();
    let id = core.start(&["true"]).id;
    core.wait_for_exit(&id);
    let err = core.input(&id, vec![key(Key::Enter, &[])]).unwrap_err();
    assert_eq!(kind(err), ErrorKind::Exited);
    let err = core.input("t99", vec![]).unwrap_err();
    assert_eq!(kind(err), ErrorKind::NotFound);
}

#[test]
fn a_bad_key_name_is_invalid() {
    let mut core = core();
    let id = core.start(&["sleep", "30"]).id;
    let bad = serde_json::json!({"id": id, "events": [{"type": "key", "key": "enter"}]});
    match core.conn.request("terminal.input", bad) {
        Err(Error::Rpc(e)) => assert_eq!(e.data.kind, ErrorKind::Invalid),
        other => panic!("{other:?}"),
    }
}
