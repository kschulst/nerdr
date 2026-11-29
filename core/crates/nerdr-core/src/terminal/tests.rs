use super::*;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

struct Running {
    pid: i32,
    handle: Handle,
    events: Receiver<Event>,
}

fn start_with(argv: &[&str], env: &[(&str, &str)]) -> Running {
    start_costly(argv, env, Duration::ZERO)
}

/// `screen_cost` is spent in the terminal thread for every screen it sends, like a large
/// screen on a slow machine.
fn start_costly(argv: &[&str], env: &[(&str, &str)], screen_cost: Duration) -> Running {
    let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    let env: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let spawned = pty::spawn(&pty::Spec {
        argv: &argv,
        cwd: Path::new("/"),
        cols: 80,
        rows: 24,
        base_env: None,
        env: &env,
        cell_px: (0, 0),
    })
    .unwrap();
    let pid = spawned.pid;
    let (tx, events) = mpsc::channel();
    let handle = start("t", spawned, 80, 24, &Display::default(), move |e| {
        if matches!(e, Event::Screen(_)) {
            std::thread::sleep(screen_cost);
        }
        let _ = tx.send(e);
    });
    Running {
        pid,
        handle,
        events,
    }
}

fn start_sh(script: &str) -> Running {
    start_with(&["sh", "-c", script], &[])
}

impl Running {
    fn read(&self) -> String {
        let (tx, rx) = mpsc::channel();
        self.handle.send(Command::Read {
            lines: None,
            reply: Box::new(move |t| {
                let _ = tx.send(t);
            }),
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn wait_for_text(&self, wanted: &str) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let text = self.read();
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

    fn exit(&self) -> Exit {
        loop {
            match self.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::Exited(exit) => return exit,
                Event::Gone => panic!("gone before exit"),
                _ => {}
            }
        }
    }

    fn wait_gone(&self) {
        while !matches!(
            self.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Gone
        ) {}
    }
}

impl Running {
    fn background_pid(&self) -> i32 {
        self.wait_for_text("bg=")
            .split("bg=")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

fn wait_dead(pid: i32) {
    let end = Instant::now() + Duration::from_secs(5);
    while alive(pid) {
        assert!(Instant::now() < end, "pid {pid} is still alive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_shell_shows_its_prompt_without_any_input() {
    let t = start_with(
        &["sh", "-i"],
        &[("PS1", "ready> "), ("PATH", "/usr/bin:/bin")],
    );
    t.wait_for_text("ready>");
    t.handle.send(Command::Stop);
    t.wait_gone();
}

#[test]
fn the_exit_code_is_reported() {
    let t = start_sh("echo bye; exit 4");
    let exit = t.exit();
    assert_eq!((exit.code, exit.signal), (Some(4), None));
    assert!(
        t.read().contains("bye"),
        "the last output survives the exit"
    );
}

#[test]
fn a_signal_is_reported() {
    let exit = start_sh("kill -TERM $$").exit();
    assert_eq!((exit.code, exit.signal), (None, Some(libc::SIGTERM)));
}

#[test]
fn the_environment_from_the_spec_reaches_the_program() {
    let t = start_with(
        &["sh", "-c", "echo $NERDR_CORE_TERMINAL"],
        &[("NERDR_CORE_TERMINAL", "t9")],
    );
    t.wait_for_text("t9");
}

#[test]
fn the_program_has_a_controlling_terminal() {
    let t = start_sh("test -t 0 && test -t 1 && ps -o tty= -p $$ | grep -q ttys && echo tty-ok");
    t.wait_for_text("tty-ok");
}

#[test]
fn exit_is_reported_while_a_background_process_holds_the_pty() {
    let t = start_sh(r#"(trap "" HUP; sleep 30) & echo bg=$!; exit 4"#);
    assert_eq!(t.exit().code, Some(4));
    let bg = t.background_pid();
    t.handle.send(Command::Stop);
    t.wait_gone();
    wait_dead(bg);
}

#[test]
fn stop_hangs_up_the_whole_process_group() {
    let t = start_sh("sleep 30 & echo bg=$!; wait");
    let bg = t.background_pid();
    t.handle.send(Command::Stop);
    t.exit();
    t.wait_gone();
    wait_dead(bg);
}

#[test]
fn stop_sends_hangup() {
    let t = start_sh("exec sleep 30");
    t.handle.send(Command::Stop);
    assert_eq!(t.exit().signal, Some(libc::SIGHUP));
    t.wait_gone();
}

#[test]
fn a_program_that_ignores_hangup_is_killed_after_the_deadline() {
    let t = start_sh(r#"trap "" HUP; echo ready; while :; do sleep 1; done"#);
    t.wait_for_text("ready");
    let started = Instant::now();
    t.handle.send(Command::Stop);
    assert_eq!(t.exit().signal, Some(libc::SIGKILL));
    assert!(started.elapsed() >= Duration::from_secs(2));
    t.wait_gone();
}

#[test]
fn an_exited_terminal_whose_handles_are_gone_ends_its_thread() {
    let Running { handle, events, .. } = start_sh("exit 0");
    drop(handle);
    while !matches!(
        events.recv_timeout(Duration::from_secs(5)).unwrap(),
        Event::Gone
    ) {}
}

#[test]
fn a_program_that_never_reads_its_input_does_not_stop_its_output() {
    let t = start_sh(
        r#"stty raw -echo; i=0; while [ $i -lt 300 ]; do printf '\033[c'; i=$((i+1)); done; echo done-writing; sleep 5"#,
    );
    t.wait_for_text("done-writing");
    t.handle.send(Command::Stop);
    t.wait_gone();
}

#[test]
fn stop_kills_a_member_that_ignores_hangup_after_the_leader_died() {
    let t = start_sh(r#"(trap "" HUP; exec sleep 30) & echo bg=$!; exec sleep 31"#);
    let bg = t.background_pid();
    let started = Instant::now();
    t.handle.send(Command::Stop);
    assert_eq!(t.exit().signal, Some(libc::SIGHUP));
    t.wait_gone();
    wait_dead(bg);
    assert!(started.elapsed() >= Duration::from_secs(2));
}

#[test]
fn stop_on_an_exited_terminal_ends_what_is_left_of_the_group() {
    let t = start_sh(r#"trap "" HUP; sleep 30 & echo bg=$!; exit 0"#);
    let bg = t.background_pid();
    t.exit();
    t.handle.send(Command::Stop);
    t.wait_gone();
    wait_dead(bg);
}

#[test]
fn stop_on_an_exited_terminal_with_an_empty_group_is_quick() {
    let t = start_sh("exit 0");
    t.exit();
    let started = Instant::now();
    t.handle.send(Command::Stop);
    t.wait_gone();
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn the_leader_stays_unreaped_until_the_terminal_is_gone() {
    let t = start_sh("exit 0");
    t.exit();
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let waitable = |info: &mut libc::siginfo_t| unsafe {
        libc::waitid(
            libc::P_PID,
            t.pid as libc::id_t,
            info,
            libc::WEXITED | libc::WNOWAIT | libc::WNOHANG,
        )
    };
    assert_eq!(waitable(&mut info), 0);
    assert_eq!(
        unsafe { info.si_pid() },
        t.pid,
        "the leader is still a zombie"
    );
    t.handle.send(Command::Stop);
    t.wait_gone();
    assert_eq!(waitable(&mut info), -1, "reaped once the terminal is gone");
}

fn first_row(frame: &Frame) -> String {
    frame.lines[0]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect()
}

fn next_screen(r: &Running, wait: Duration) -> Option<Arc<Frame>> {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match r.events.recv_timeout(left) {
            Ok(Event::Screen(frame)) => return Some(frame),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

#[test]
fn a_watched_terminal_sends_its_screen_and_then_only_when_it_changes() {
    let r = start_sh("echo hello; sleep 30");
    r.wait_for_text("hello");
    r.handle.send(Command::Watch(true));
    let frame = next_screen(&r, Duration::from_secs(5)).expect("a screen");
    assert_eq!(first_row(&frame), "hello");
    assert!(next_screen(&r, Duration::from_millis(200)).is_none());
    r.handle.send(Command::Stop);
    r.wait_gone();
}

#[test]
fn an_open_hold_without_more_output_is_shown_after_the_limit() {
    let r = start_sh("printf '\\033[?2026hDEAD-MID-DRAW\\n'; sleep 30");
    r.handle.send(Command::Watch(true));
    let start = Instant::now();
    let mut text = String::new();
    while let Some(frame) = next_screen(&r, Duration::from_secs(4)) {
        text = first_row(&frame);
        if text.contains("DEAD-MID-DRAW") {
            break;
        }
    }
    assert!(text.contains("DEAD-MID-DRAW"), "{text:?}");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
    r.handle.send(Command::Stop);
    r.wait_gone();
}

#[test]
fn a_terminal_nobody_watches_sends_no_screens() {
    let r = start_sh("echo hello; sleep 30");
    r.wait_for_text("hello");
    assert!(next_screen(&r, Duration::from_millis(200)).is_none());
    r.handle.send(Command::Watch(true));
    assert!(next_screen(&r, Duration::from_secs(5)).is_some());
    r.handle.send(Command::Watch(false));
    r.handle.send(Command::Stop);
    r.wait_gone();
}

#[test]
fn a_screen_that_takes_longer_than_a_frame_does_not_slow_the_reading_to_one_line_a_screen() {
    let lines = 100;
    let script = format!(
        r#"L=$(printf '%0900d' 0); read x; n=0; while [ $n -lt {lines} ]; do echo "$L"; n=$((n+1)); done; echo done-all; sleep 30"#
    );
    let r = start_costly(&["sh", "-c", &script], &[], Duration::from_millis(30));
    r.handle.send(Command::Watch(true));
    next_screen(&r, Duration::from_secs(5)).expect("a screen");
    r.handle.send(Command::Input {
        events: vec![InputEvent::Text { text: "\n".into() }],
        reply: Box::new(|result| result.unwrap()),
    });
    let mut screens = 0;
    loop {
        let frame = next_screen(&r, Duration::from_secs(5)).expect("a screen");
        screens += 1;
        let done = frame
            .lines
            .iter()
            .any(|l| l.runs.iter().any(|run| run.text.contains("done-all")));
        if done {
            break;
        }
    }
    assert!(screens < lines / 4, "{screens} screens for {lines} lines");
    r.handle.send(Command::Stop);
    r.wait_gone();
}

#[test]
fn a_flood_gives_fewer_screens_than_ticks_and_the_last_one_is_whole() {
    let r = start_sh("seq 1 3000; sleep 30");
    r.handle.send(Command::Watch(true));
    r.wait_for_text("3000");
    let mut last = None;
    let mut count = 0;
    while let Some(frame) = next_screen(&r, Duration::from_millis(200)) {
        last = Some(frame);
        count += 1;
    }
    let last = last.expect("a screen");
    assert!(count < 200, "{count} screens");
    let text: Vec<String> = last
        .lines
        .iter()
        .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect())
        .collect();
    assert!(text.iter().any(|l| l == "3000"), "{text:?}");
    r.handle.send(Command::Stop);
    r.wait_gone();
}

fn bells_before_exit(t: &Running) -> usize {
    let mut bells = 0;
    loop {
        match t.events.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Bell => bells += 1,
            Event::Exited(_) => return bells,
            Event::Gone => panic!("gone before exit"),
            _ => {}
        }
    }
}

#[test]
fn a_bell_from_the_program_is_an_event_before_it_exits() {
    let t = start_sh("printf '\\a'");
    assert_eq!(bells_before_exit(&t), 1);
}

#[test]
fn bells_in_one_read_are_one_event() {
    let t = start_sh("printf '\\a\\a\\a'");
    assert_eq!(bells_before_exit(&t), 1);
}

#[test]
fn coalesce_keeps_the_newest_of_a_kind_and_every_one_of_a_kind_that_asks() {
    let exit = |code| {
        Event::Exited(Exit {
            code: Some(code),
            signal: None,
        })
    };
    let merged = coalesce(vec![Event::Bell, exit(1), Event::Bell, exit(2)]);
    let kinds: Vec<_> = merged
        .iter()
        .map(|e| match e {
            Event::Bell => "bell".to_string(),
            Event::Exited(x) => format!("exit{}", x.code.unwrap()),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(kinds, ["exit1", "bell", "exit2"]);
}

/// What the program reports before it exits, in order.
fn events_before_exit(t: &Running) -> Vec<String> {
    let mut seen = Vec::new();
    loop {
        match t.events.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Title(title) => seen.push(format!("title {title}")),
            Event::Cwd(cwd) => seen.push(format!("cwd {cwd}")),
            Event::Exited(_) => return seen,
            Event::Gone => panic!("gone before exit"),
            _ => {}
        }
    }
}

#[test]
fn the_title_from_osc_0_and_2_is_an_event() {
    let t = start_sh(r"printf '\033]0;one\007\033]2;two\033\\'");
    assert_eq!(events_before_exit(&t), ["title two"]);
}

#[test]
fn osc_7_gives_the_path_and_not_the_uri() {
    let t = start_sh(r"printf '\033]7;file://host/tmp/a%%20b\007'");
    assert_eq!(events_before_exit(&t), ["cwd /tmp/a b"]);
}

#[test]
fn the_os_tells_the_foreground_program_and_where_it_is() {
    let t = start_sh("cd /usr; read x");
    let end = Instant::now() + Duration::from_secs(5);
    let (mut process, mut cwd) = (None, None);
    while (process.is_none() || cwd.as_deref() != Some("/usr")) && Instant::now() < end {
        match t.events.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Foreground(p) => process = Some(p),
            Event::Cwd(c) => cwd = Some(c),
            _ => {}
        }
    }
    assert_eq!(process.map(|p| p.pid as i32), Some(t.pid));
    assert_eq!(cwd.as_deref(), Some("/usr"));
    t.handle.send(Command::Stop);
    t.wait_gone();
}

#[test]
fn a_program_that_reports_its_directory_is_not_asked_again() {
    let t = start_sh(r"printf '\033]7;file:///tmp\007'; cd /usr; sleep 2.5");
    let cwds: Vec<String> = events_before_exit(&t)
        .into_iter()
        .filter(|e| e.starts_with("cwd"))
        .collect();
    assert_eq!(cwds, ["cwd /tmp"]);
}
