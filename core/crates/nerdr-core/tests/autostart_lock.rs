mod common;

use common::{Kill, Scratch};
use nerdr_core::autostart::connect_or_start;
use nerdr_core::server::lock_path;
use std::fs::File;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

/// A real core cannot hold the lock and wait to listen, so the test holds the
/// lock and forwards to a core on another socket.
#[test]
fn a_client_whose_core_lost_waits_for_the_winner_to_listen() {
    let client_side = Scratch::new();
    let core = Scratch::new();
    let _core = Kill(core.command().spawn().unwrap());
    core.wait_until_listening();

    std::env::set_var("NERDR_CORE_SOCKET", client_side.socket());
    std::env::set_var("NERDR_CORE_SESSION", &client_side.session);
    std::env::set_var("XDG_STATE_HOME", client_side.state());
    let winner_lock = File::create(lock_path(&client_side.socket())).unwrap();
    winner_lock.lock().unwrap();

    let client = std::thread::spawn(|| connect_or_start(Path::new(common::BIN)));
    std::thread::sleep(Duration::from_millis(500));
    let listener = UnixListener::bind(client_side.socket()).unwrap();
    let target = core.socket();
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            forward(incoming.unwrap(), UnixStream::connect(&target).unwrap());
        }
    });

    let (mut conn, _lost) = client.join().unwrap().unwrap();
    conn.hello().unwrap();
    drop(winner_lock);
}

fn forward(client: UnixStream, core: UnixStream) {
    let (mut from_client, mut to_core) = (client.try_clone().unwrap(), core.try_clone().unwrap());
    let (mut to_client, mut from_core) = (client, core);
    std::thread::spawn(move || std::io::copy(&mut from_client, &mut to_core));
    std::thread::spawn(move || std::io::copy(&mut from_core, &mut to_client));
}
