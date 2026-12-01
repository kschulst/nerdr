use crate::hub::{ConnId, Outgoing};
use nerdr_core_protocol::rpc::JsonRpc;
use nerdr_core_protocol::NotificationType;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Serialize)]
pub(crate) struct Line<'a, P: Serialize> {
    pub(crate) jsonrpc: JsonRpc,
    pub(crate) method: &'static str,
    pub(crate) params: &'a P,
}

/// The connections that asked for `events.*`.
#[derive(Default)]
pub struct Subscribers(HashMap<ConnId, Sender<Outgoing>>);

impl Subscribers {
    pub fn add(&mut self, conn: ConnId, out: Sender<Outgoing>) {
        self.0.insert(conn, out);
    }

    pub fn remove(&mut self, conn: ConnId) {
        self.0.remove(&conn);
    }

    /// Encoded once and shared, so the cost does not grow with the number of subscribers.
    pub fn emit<N: NotificationType>(&self, params: &N::Params) {
        if self.0.is_empty() {
            return;
        }
        let line = Line {
            jsonrpc: JsonRpc,
            method: N::NAME,
            params,
        };
        let Ok(line) = serde_json::to_string(&line) else {
            return;
        };
        let line: Arc<str> = line.into();
        for out in self.0.values() {
            let _ = out.send(Outgoing::Event(line.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::methods::EventBell;
    use nerdr_core_protocol::terminal::IdParams;
    use serde_json::Value;
    use std::sync::mpsc::{channel, Receiver};

    fn id(id: &str) -> IdParams {
        IdParams { id: id.into() }
    }

    fn line(rx: &Receiver<Outgoing>) -> Option<Value> {
        match rx.try_recv() {
            Ok(Outgoing::Event(line)) => Some(serde_json::from_str(&line).unwrap()),
            Ok(_) => panic!("expected an event"),
            Err(_) => None,
        }
    }

    #[test]
    fn every_subscriber_gets_a_notification_without_an_id() {
        let mut subscribers = Subscribers::default();
        let (a, a_rx) = channel();
        let (b, b_rx) = channel();
        subscribers.add(1, a);
        subscribers.add(2, b);
        subscribers.emit::<EventBell>(&id("t1"));
        for rx in [&a_rx, &b_rx] {
            let value = line(rx).unwrap();
            assert_eq!(value["jsonrpc"], "2.0");
            assert_eq!(value["method"], "events.bell");
            assert_eq!(value["params"]["id"], "t1");
            assert!(value.get("id").is_none());
        }
    }

    #[test]
    fn a_removed_subscriber_gets_nothing() {
        let mut subscribers = Subscribers::default();
        let (a, rx) = channel();
        subscribers.add(1, a);
        subscribers.remove(1);
        subscribers.emit::<EventBell>(&id("t1"));
        assert!(line(&rx).is_none());
    }

    #[test]
    fn subscribing_twice_still_gives_one_copy() {
        let mut subscribers = Subscribers::default();
        let (a, rx) = channel();
        subscribers.add(1, a.clone());
        subscribers.add(1, a);
        subscribers.emit::<EventBell>(&id("t1"));
        assert!(line(&rx).is_some());
        assert!(line(&rx).is_none());
    }
}
