mod common;

use common::{Kill, Scratch, BIN};
use nerdr_core::autostart::connect_or_start;
use std::path::Path;

#[test]
fn a_client_starts_the_core_with_a_clean_environment() {
    let s = Scratch::new();
    // SAFETY of set_var: this file holds one test, so no other thread reads the environment.
    std::env::set_var("NERDR_CORE_SOCKET", s.socket());
    std::env::set_var("NERDR_CORE_SESSION", &s.session);
    std::env::set_var("XDG_STATE_HOME", s.state());
    std::env::set_var("CLAUDECODE", "1");
    std::env::set_var("CLAUDE_CODE_CHILD_SESSION", "1");
    std::env::set_var("TMUX", "/tmp/tmux-1/default,1,0");

    let (mut conn, child) = connect_or_start(Path::new(BIN)).unwrap();
    let _core = Kill(child.expect("this call started the core"));
    conn.hello().unwrap();

    let log = std::fs::read_to_string(s.log()).unwrap();
    let removed = log
        .lines()
        .find(|l| l.contains("removed from the environment"))
        .unwrap_or_else(|| panic!("no removal logged:\n{log}"));
    for name in ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "TMUX"] {
        assert!(
            removed.split_whitespace().any(|w| w == name),
            "{name} in {removed}"
        );
    }
    assert!(!removed.split_whitespace().any(|w| w == "PATH"));

    let (_, second) = connect_or_start(Path::new(BIN)).unwrap();
    assert!(second.is_none(), "a running core is reused");
}
