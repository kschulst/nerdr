//! Its own test binary, since the commands read the core's place from the environment.

#[allow(dead_code)] // only the core binary is used here
mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use nerdr_client::cores;
use nerdr_client::link::Core;

#[test]
fn a_removed_core_is_stopped_and_leaves_the_list() {
    let folder = PathBuf::from(format!("/tmp/nk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("state")).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    // SAFETY: the only test in this binary, so no other thread reads the environment.
    unsafe {
        std::env::set_var("NERDR_CORE", common::core_binary());
        std::env::set_var("NERDR_CORE_SOCKET", folder.join("kprov0.sock"));
        std::env::set_var("XDG_STATE_HOME", folder.join("state"));
        std::env::remove_var("NERDR_CORE_SESSION");
    }
    let core = Core::named("kprov1").unwrap();
    assert_eq!(cores::rename(&core, "fagdag").unwrap().name.as_deref(), Some("fagdag"));
    let ids = || cores::list(true).unwrap().into_iter().map(|c| (c.id, c.name)).collect::<Vec<_>>();
    assert_eq!(ids(), [("kprov1".to_string(), Some("fagdag".to_string()))]);
    assert!(cores::forget("kprov1").is_err(), "a core that runs is not forgotten");

    cores::remove(&core).unwrap();
    assert!(!core.socket().exists());
    assert_eq!(ids(), []);
    let _ = std::fs::remove_dir_all(&folder);
}
