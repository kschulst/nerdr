mod common;

use common::{IsolatedCore, wait_for};
use nerdr_client::event::Event;
use nerdr_client::link::Message;
use serde_json::json;

#[test]
fn hello_and_calls_with_an_id_give_replies_to_the_right_id() {
    let core = IsolatedCore::start();
    let (mut link, receiver) = core.connect();

    let first = link.call_value("terminal.list", json!({})).unwrap();
    let second = link.call_value("terminal.list", json!({})).unwrap();
    assert_ne!(first, second);
    for id in [first, second] {
        let result = wait_for(&receiver, |m| match m {
            Message::Reply { id: i, result } if *i == id => Some(result.clone()),
            _ => None,
        });
        assert_eq!(result.unwrap()["terminals"], json!([]));
    }
}

#[test]
fn the_subscription_gives_started_when_a_terminal_starts() {
    let core = IsolatedCore::start();
    let (mut link, receiver) = core.connect();

    let subscribe = link.call_value("events.subscribe", json!({})).unwrap();
    wait_for(&receiver, |m| matches!(m, Message::Reply { id, .. } if *id == subscribe).then_some(()));
    let start = link.call_value("terminal.start", json!({"command": ["sleep", "60"], "cwd": "/tmp"})).unwrap();
    // The event can come before the reply, so both are read in the same loop.
    let (mut started, mut reply) = (None, None);
    wait_for(&receiver, |m| {
        match m {
            Message::Event(Event::Started(t)) => started = Some(t.id.clone()),
            Message::Reply { id, result: Ok(v) } if *id == start => reply = Some(v["id"].as_str().unwrap().to_string()),
            _ => {}
        }
        (started.is_some() && reply.is_some()).then_some(())
    });
    assert_eq!(started, reply);

    link.call_value("terminal.stop", json!({"id": reply.unwrap()})).unwrap();
}

#[test]
fn when_the_core_stops_the_link_is_closed() {
    let core = IsolatedCore::start();
    let (_link, receiver) = core.connect();
    drop(core);

    wait_for(&receiver, |m| matches!(m, Message::Closed(_)).then_some(()));
}

#[test]
fn a_core_of_the_same_version_gives_no_mismatch() {
    let core = IsolatedCore::start();
    let (link, _receiver) = core.connect();
    assert_eq!(link.version_mismatch(), None);
}

#[test]
fn a_core_with_a_terminal_running_stops() {
    let mut core = IsolatedCore::start();
    let (mut link, receiver) = core.connect();
    let start = link.call_value("terminal.start", json!({"command": ["sleep", "60"], "cwd": "/tmp"})).unwrap();
    wait_for(&receiver, |m| matches!(m, Message::Reply { id, result: Ok(_) } if *id == start).then_some(()));
    drop(link);

    nerdr_client::link::stop(&nerdr_client::link::Core::at(&core.socket)).unwrap();
    assert!(core.exits_within(common::WAIT), "the core did not stop");
}
