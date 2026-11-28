use super::*;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

struct Running {
    handle: Handle,
    events: Receiver<Event>,
}

fn start_with(argv: &[&str], env: &[(&str, &str)]) -> Running {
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
        env: &env,
    })
    .unwrap();
    let (tx, events) = mpsc::channel();
    let handle = start("t", spawned, 80, 24, move |e| {
        let _ = tx.send(e);
    });
    Running { handle, events }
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
        match self.events.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Exited(exit) => exit,
            Event::Gone => panic!("gone before exit"),
        }
    }

    fn wait_gone(&self) {
        while !matches!(
            self.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Gone
        ) {}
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
fn a_program_asking_for_device_attributes_gets_an_answer() {
    let t = start_sh(
        r#"stty raw -echo; printf '\033[c'; r=$(dd bs=1 count=3 2>/dev/null); case $r in *'[?'*) exit 7;; esac; exit 1"#,
    );
    assert_eq!(t.exit().code, Some(7));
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
    let text = t.read();
    let bg: i32 = text
        .split("bg=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    t.handle.send(Command::Stop);
    t.wait_gone();
    unsafe { libc::kill(bg, libc::SIGKILL) };
    wait_dead(bg);
}

#[test]
fn stop_hangs_up_the_whole_process_group() {
    let t = start_sh("sleep 30 & echo bg=$!; wait");
    let text = t.wait_for_text("bg=");
    let bg: i32 = text
        .split("bg=")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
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
    let Running { handle, events } = start_sh("exit 0");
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
