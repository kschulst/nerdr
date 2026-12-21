mod common;

use common::{Kill, Scratch, BIN};
use nerdr_core_protocol::methods::TerminalList;
use serde_json::Value;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

struct Env {
    s: Scratch,
    _core: Kill,
}

impl Env {
    fn new() -> Env {
        let s = Scratch::new();
        let core = Kill(s.command().spawn().unwrap());
        s.wait_until_listening();
        Env { s, _core: core }
    }

    /// As from a shell outside the core, also when the tests run in one of its terminals.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .current_dir(&self.s.dir)
            .env("NERDR_CORE_SOCKET", self.s.socket())
            .env("NERDR_CORE_SESSION", &self.s.session)
            .env("XDG_STATE_HOME", self.s.state())
            .env_remove("NERDR_CORE_TERMINAL");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

#[test]
fn start_then_read_shows_the_prompt() {
    let env = Env::new();
    let id = env.ok(&["start", "zsh", "-f"]).trim().to_string();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let text = env.ok(&["read", &id]);
        if text.trim_end().ends_with('%') {
            break;
        }
        assert!(Instant::now() < deadline, "no prompt, got {text:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    env.ok(&["stop", &id]);
}

#[test]
fn json_is_the_api_result_unchanged() {
    let env = Env::new();
    let started: Value =
        serde_json::from_str(&env.ok(&["start", "--json", "sleep", "30"])).unwrap();
    assert!(started["id"].is_string() && started["pid"].is_u64());
    let listed: Value = serde_json::from_str(&env.ok(&["ls", "--json"])).unwrap();

    let mut conn = env.s.connect().unwrap();
    conn.hello().unwrap();
    let direct = conn
        .request(
            <TerminalList as nerdr_core_protocol::methods::Method>::NAME,
            serde_json::json!({}),
        )
        .unwrap();
    assert_eq!(listed, direct);
    assert_eq!(listed["terminals"][0], started);
}

#[test]
fn start_uses_the_callers_directory() {
    let env = Env::new();
    env.ok(&["start", "sleep", "30"]);
    let listed: Value = serde_json::from_str(&env.ok(&["ls", "--json"])).unwrap();
    let cwd = listed["terminals"][0]["cwd"].as_str().unwrap();
    assert_eq!(
        std::fs::canonicalize(cwd).unwrap(),
        std::fs::canonicalize(&env.s.dir).unwrap()
    );
}

#[test]
fn stop_reports_how_it_ended() {
    let env = Env::new();
    let id = env.ok(&["start", "sleep", "30"]).trim().to_string();
    assert_eq!(env.ok(&["stop", &id]), format!("{id}: signal 1\n"));
    assert_eq!(env.ok(&["ls"]), "");
}

#[test]
fn errors_have_exit_codes() {
    let env = Env::new();
    let out = env.run(&["read", "t99"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("t99"));

    let out = env.run(&["read", "--json", "t99"]);
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["data"]["kind"], "not_found");

    assert_eq!(env.run(&["start"]).status.code(), Some(2));
}

#[test]
fn send_with_enter_reaches_the_program_as_one_call() {
    let env = Env::new();
    let id = env
        .ok(&["start", "sh", "-c", "read l; echo got:$l"])
        .trim()
        .to_string();
    assert_eq!(env.ok(&["send", &id, "hei du", "--enter"]), "");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !env.ok(&["read", &id]).contains("got:hei du") {
        assert!(Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn send_from_a_terminal_marks_the_text_with_the_sender() {
    let env = Env::new();
    let id = env
        .ok(&["start", "sh", "-c", "read l; echo got:$l"])
        .trim()
        .to_string();
    let sent = env
        .command(&["send", &id, "push", "--enter"])
        .env("NERDR_CORE_TERMINAL", "t9")
        .output()
        .unwrap();
    assert!(sent.status.success());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !env.ok(&["read", &id]).contains("got:[nerdr from t9] push") {
        assert!(Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn send_brackets_the_text_so_enter_stays_a_key() {
    let env = Env::new();
    let text = "blåbær æøå ".repeat(18);
    let expected_len = "\x1b[200~".len() + text.len() + "\x1b[201~".len() + 1;
    let script = format!(
        "printf '\\033[?2004h'; stty raw -echo; head -c {expected_len} | tr '\\033\\r' 'E^'; echo"
    );
    let id = env.ok(&["start", "sh", "-c", &script]).trim().to_string();
    std::thread::sleep(Duration::from_millis(300));
    env.ok(&["send", &id, &text, "--enter"]);
    let want = format!("E[200~{text}E[201~^");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let read = env.ok(&["read", &id]);
        if read.replace('\n', "").contains(&want) {
            break;
        }
        assert!(Instant::now() < deadline, "got {read:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn label_sets_and_removes_and_ls_shows_the_labels() {
    let env = Env::new();
    let id = env.ok(&["start", "sleep", "30"]).trim().to_string();
    assert_eq!(env.ok(&["label", &id, "a=1", "b=2"]), "a=1\nb=2\n");
    assert_eq!(env.ok(&["label", &id, "--remove", "a"]), "b=2\n");
    let ls = env.ok(&["ls"]);
    assert!(ls.contains("b=2") && !ls.contains("a=1"), "{ls}");
    let json: Value = serde_json::from_str(&env.ok(&["label", "--json", &id, "c=3"])).unwrap();
    assert_eq!(json["labels"]["c"], "3");
    let bad = env.run(&["label", &id, "=x"]);
    assert!(!bad.status.success());
    env.ok(&["stop", &id]);
}

#[test]
fn ls_shows_the_title_the_program_set() {
    let env = Env::new();
    let id = env
        .ok(&[
            "start",
            "sh",
            "-c",
            r"printf '\033]0;Fix the tests\007'; sleep 30",
        ])
        .trim()
        .to_string();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let listing = env.ok(&["ls"]);
        if listing.contains("Fix the tests") {
            assert!(listing.contains("TITLE"));
            break;
        }
        assert!(std::time::Instant::now() < end, "{listing}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    env.ok(&["stop", &id]);
}

#[test]
fn wait_prints_the_status_and_a_timeout_fails() {
    let env = Env::new();
    let script = r"printf '\033]7501;state=blocked:kind=permission:msg=RWRpdCBhLnJz\007'; read x";
    let id = env.ok(&["start", "sh", "-c", script]).trim().to_string();
    let out = env.ok(&["wait", &id, "--status", "blocked", "--timeout", "5"]);
    assert_eq!(out.trim(), "blocked permission: Edit a.rs");
    assert!(env.ok(&["ls"]).contains("blocked permission"));
    let late = env.run(&["wait", &id, "--status", "idle", "--timeout", "0.2"]);
    assert_eq!(late.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&late.stderr).contains("did not get there"));
    env.ok(&["send", &id, "--enter"]);
}
