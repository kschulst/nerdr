mod common;

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use common::{IsolatedCore, WAIT};
use nerdr_client::id::TerminalId;
use nerdr_client::link::{CallId, Link, Message};
use nerdr_client::roster::Roster;
use nerdr_client::terminal::{Labels, Life, Terminal, mark_seen};
use nerdr_client::time::Timestamp;
use nerdr_core_protocol::rpc::RpcError;
use nerdr_core_protocol::terminal::ListResult;
use serde_json::{Value, json};

type Reply = Result<Value, RpcError>;

/// A client that holds a `Roster` the way the views will: events are applied as
/// they arrive, also while it waits for a reply.
struct Client {
    link: Link,
    receiver: Receiver<Message>,
    roster: Roster,
    replies: HashMap<CallId, Reply>,
}

impl Client {
    fn pump_one(&mut self, left: std::time::Duration) {
        match self.receiver.recv_timeout(left).expect("nothing came in time") {
            Message::Event(event) => {
                self.roster.apply(&event, &|_| None);
            }
            Message::Reply { id, result } => {
                self.replies.insert(id, result);
            }
            Message::Invalid(line) => panic!("invalid line: {line}"),
            Message::Closed(why) => panic!("closed: {why}"),
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.link.call_value(method, params).unwrap();
        let start = Instant::now();
        loop {
            if let Some(reply) = self.replies.remove(&id) {
                return reply.unwrap_or_else(|e| panic!("{method} failed: {e}"));
            }
            self.pump_one(WAIT.checked_sub(start.elapsed()).expect("no reply in time"));
        }
    }

    fn settle(&mut self, what: &str, done: impl Fn(&Roster) -> bool) {
        let start = Instant::now();
        while !done(&self.roster) {
            let left = WAIT.checked_sub(start.elapsed()).unwrap_or_else(|| panic!("never settled: {what}"));
            self.pump_one(left);
        }
    }

    fn assert_equals_the_core(&mut self) {
        let list: ListResult = serde_json::from_value(self.call("terminal.list", json!({}))).unwrap();
        let mut expected: Vec<Terminal> = list.terminals.iter().map(|t| Terminal::from_core(t, &list.sessions)).collect();
        expected.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(self.roster.terminals(), expected.as_slice());
        let mut sessions = self.roster.sessions().to_vec();
        let mut core_sessions = list.sessions;
        sessions.sort_by(|a, b| a.id.cmp(&b.id));
        core_sessions.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(sessions, core_sessions);
    }
}

#[test]
fn the_roster_after_the_events_equals_terminal_list() {
    let core = IsolatedCore::start();
    let (link, receiver) = core.connect();
    let mut client = Client { link, receiver, roster: Roster::default(), replies: HashMap::new() };

    let list: ListResult = serde_json::from_value(client.call("events.subscribe", json!({}))).unwrap();
    client.roster.replace(&list, &|_| None);

    let labels = Labels::for_claude_start(None, false);
    let started = client.call("terminal.start", json!({ "command": ["sleep", "60"], "cwd": "/tmp", "labels": labels }));
    let first = TerminalId::from(started["id"].as_str().unwrap());
    let session = started["session"].as_str().unwrap().to_string();
    client.settle("the terminal started", |r| r.get(&first).is_some());
    assert!(client.roster.get(&first).unwrap().labels.for_claude);
    client.assert_equals_the_core();

    let at = Timestamp::from_millis(1_700_000_000_000);
    client.call("terminal.label", serde_json::to_value(mark_seen(&first, at)).unwrap());
    client.settle("the terminal was marked", |r| r.get(&first).unwrap().labels.seen == Some(at));

    client.call("session.rename", json!({ "id": session, "name": "omdøpt" }));
    client.settle("the session got a new name", |r| r.get(&first).unwrap().session_name == "omdøpt");
    client.assert_equals_the_core();

    let second = client.call(
        "terminal.start",
        json!({ "command": ["sh", "-c", "exit 3"], "cwd": "/tmp", "session": session }),
    );
    let second = TerminalId::from(second["id"].as_str().unwrap());
    client.settle("the second exited", |r| r.get(&second).is_some_and(|t| matches!(t.life, Life::Exited(_))));
    client.assert_equals_the_core();

    for id in [&first, &second] {
        client.call("terminal.stop", json!({ "id": id }));
    }
    client.settle("both were stopped", |r| r.terminals().is_empty());
    client.assert_equals_the_core();
}
