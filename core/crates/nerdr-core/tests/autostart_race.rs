mod common;

use common::{Kill, Scratch, BIN};
use nerdr_core::autostart::connect_or_start;
use std::path::Path;

#[test]
fn two_clients_starting_at_once_share_one_core() {
    let s = Scratch::new();
    std::env::set_var("NERDR_CORE_SOCKET", s.socket());
    std::env::set_var("NERDR_CORE_SESSION", &s.session);
    std::env::set_var("XDG_STATE_HOME", s.state());

    let start = || std::thread::spawn(|| connect_or_start(Path::new(BIN)).unwrap());
    let (a, b) = (start(), start());
    let (mut conn_a, child_a) = a.join().unwrap();
    let (mut conn_b, child_b) = b.join().unwrap();
    let _guards: Vec<Kill> = [child_a, child_b].into_iter().flatten().map(Kill).collect();

    conn_a.hello().unwrap();
    conn_b.hello().unwrap();

    let log = std::fs::read_to_string(s.log()).unwrap();
    assert_eq!(log.matches("listening on").count(), 1, "{log}");
}
