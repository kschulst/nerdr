mod common;

use common::{Scratch, BIN};
use nerdr_core::autostart::connect_or_start;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn a_core_that_fails_before_the_log_exists_reports_why() {
    let s = Scratch::new();
    let open = s.dir.join("open");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY of set_var: this file holds one test, so no other thread reads the environment.
    std::env::set_var("NERDR_CORE_SOCKET", open.join("s.sock"));
    std::env::set_var("NERDR_CORE_SESSION", &s.session);
    std::env::set_var("XDG_STATE_HOME", s.state());

    let err = connect_or_start(Path::new(BIN))
        .err()
        .expect("the core fails");
    let text = err.to_string();
    assert!(text.contains("chmod 700"), "{text}");
    assert!(!s.log().exists());
}
