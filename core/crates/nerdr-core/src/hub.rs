use crate::handover::{Handover, Kept};
use crate::identity::Identity;
use crate::log;
use crate::outlet::{Outlet, Slots};
use crate::restore::Saver;
use crate::terminal::Event;
use crate::terminals::Terminals;
use nerdr_core_protocol::methods::{
    CoreGet, CoreRename, CoreUpgrade, Discover, DisplaySet, Empty, EventsSubscribe, Hello,
    HelloResult, Method, RestoreTake, SessionList, SessionRename, TerminalAttach, TerminalDetach,
    TerminalGet, TerminalInput, TerminalLabel, TerminalList, TerminalRead, TerminalResize,
    TerminalScrollback, TerminalStart, TerminalStop, TerminalWait, METHODS, PROTOCOL_VERSION,
};
use nerdr_core_protocol::restore::TakeResult;
use nerdr_core_protocol::rpc::{JsonRpc, Outcome, Request, Response};
use nerdr_core_protocol::{ErrorKind, RpcError};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Instant;

pub type ConnId = u64;

/// Parses the params of a method whose handler answers later, or answers the
/// error and returns.
macro_rules! params_or_reply {
    ($method:ty, $params:expr, $reply:expr) => {
        match params_of::<$method>($params) {
            Ok(p) => p,
            Err(e) => return $reply.fail(e),
        }
    };
}

pub enum HubMsg {
    Connected {
        conn: ConnId,
        out: Sender<Outgoing>,
        slots: Arc<Slots>,
    },
    Request {
        conn: ConnId,
        request: Request,
    },
    Disconnected {
        conn: ConnId,
    },
    Terminal {
        id: u64,
        event: Event,
    },
    Signal(i32),
}

pub enum Outgoing {
    Response(Response),
    /// The connection's `Slots` have screens to send.
    Screens,
    /// A notification, already encoded. Sent in the order it was queued, relative to replies.
    Event(std::sync::Arc<str>),
}

/// Movable, so a terminal thread or a waiting call can answer later without
/// going through the hub.
pub struct Responder {
    id: Option<Value>,
    out: Sender<Outgoing>,
}

impl Responder {
    pub fn new(id: Option<Value>, out: Sender<Outgoing>) -> Responder {
        Responder { id, out }
    }

    pub fn fail(self, error: RpcError) {
        self.send::<()>(Err(error))
    }

    pub fn send<T: Serialize>(self, result: Result<T, RpcError>) {
        let Some(id) = self.id else { return };
        let outcome = match result.and_then(|v| {
            serde_json::to_value(v).map_err(|e| RpcError::new(ErrorKind::Internal, e.to_string()))
        }) {
            Ok(value) => Outcome::Result(value),
            Err(e) => Outcome::Error(e),
        };
        let _ = self.out.send(Outgoing::Response(Response {
            jsonrpc: JsonRpc,
            id,
            outcome,
        }));
    }
}

struct Conn {
    out: Sender<Outgoing>,
    outlet: Outlet,
    greeted: bool,
}

pub struct Hub {
    conns: HashMap<ConnId, Conn>,
    terminals: Terminals,
    identity: Identity,
    /// None in tests, which have no socket to hand over.
    kept: Option<Kept>,
}

impl Hub {
    /// `tx` is the hub's own inbox, which terminal threads report to.
    pub fn new(socket: PathBuf, tx: Sender<HubMsg>, saver: Saver, identity: Identity) -> Hub {
        Hub {
            conns: HashMap::new(),
            terminals: Terminals::new(socket, tx, saver),
            identity,
            kept: None,
        }
    }

    pub fn taken_over(
        socket: PathBuf,
        tx: Sender<HubMsg>,
        saver: Saver,
        identity: Identity,
        handover: Handover,
        screens: Vec<Vec<u8>>,
    ) -> Hub {
        Hub {
            conns: HashMap::new(),
            terminals: Terminals::taken_over(socket, tx, saver, handover, screens),
            identity,
            kept: None,
        }
    }

    pub fn keep_for_upgrade(&mut self, kept: Kept) {
        self.kept = Some(kept);
    }

    pub fn handle(&mut self, msg: HubMsg) {
        match msg {
            HubMsg::Connected { conn, out, slots } => {
                self.conns.insert(
                    conn,
                    Conn {
                        outlet: Outlet::new(slots, out.clone()),
                        out,
                        greeted: false,
                    },
                );
            }
            HubMsg::Request { conn, request } => {
                let Some(c) = self.conns.get(&conn) else {
                    return;
                };
                let reply = Responder::new(request.id, c.out.clone());
                self.call(conn, &request.method, request.params, reply);
            }
            HubMsg::Disconnected { conn } => {
                self.conns.remove(&conn);
                self.terminals.disconnect(conn);
            }
            HubMsg::Terminal { id, event } => self.terminals.event(id, event),
            HubMsg::Signal(signal) => {
                if !self.terminals.is_shutting_down() {
                    log::line(format!("got signal {signal}, stopping the terminals"));
                    self.terminals.shut_down();
                }
            }
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.terminals.next_deadline()
    }

    /// Also writes the list of terminals when it changed, once per round of messages.
    pub fn expire(&mut self, now: Instant) {
        self.terminals.expire(now);
        self.terminals.save(now);
    }

    /// True once a signal asked for shutdown and every terminal is gone.
    pub fn finished(&self) -> bool {
        self.terminals.is_shutting_down() && self.terminals.is_empty()
    }

    fn call(&mut self, conn: ConnId, method: &str, params: Value, reply: Responder) {
        if !METHODS.contains(&method) {
            return reply.fail(
                RpcError::new(
                    ErrorKind::MethodNotFound,
                    format!("unknown method {method:?}"),
                )
                .hint("rpc.discover lists the methods"),
            );
        }
        let greeted = self.conns.get(&conn).is_some_and(|c| c.greeted);
        if !greeted && method != Hello::NAME && method != Discover::NAME {
            return reply.fail(
                RpcError::new(
                    ErrorKind::InvalidRequest,
                    format!("{method} called before hello"),
                )
                .hint(format!(
                    "send hello {{\"version\": {PROTOCOL_VERSION}}} first"
                )),
            );
        }
        match method {
            Hello::NAME => {
                let result = self.hello(conn, params);
                reply.send(result);
            }
            Discover::NAME => reply.send(Ok(discover())),
            TerminalStart::NAME => {
                reply.send(params_of::<TerminalStart>(params).and_then(|p| self.terminals.start(p)))
            }
            TerminalList::NAME => reply.send(Ok(self.terminals.list())),
            TerminalGet::NAME => {
                reply.send(params_of::<TerminalGet>(params).and_then(|p| self.terminals.get(p)))
            }
            TerminalRead::NAME => {
                let p = params_or_reply!(TerminalRead, params, reply);
                self.terminals.read(p, reply)
            }
            TerminalScrollback::NAME => {
                let p = params_or_reply!(TerminalScrollback, params, reply);
                self.terminals.scrollback(p, reply)
            }
            DisplaySet::NAME => reply.send(
                params_of::<DisplaySet>(params)
                    .and_then(|p| self.terminals.set_display(conn, p))
                    .map(|()| Empty {}),
            ),
            TerminalResize::NAME => reply.send(
                params_of::<TerminalResize>(params).and_then(|p| self.terminals.resize(conn, p)),
            ),
            TerminalInput::NAME => {
                let p = params_or_reply!(TerminalInput, params, reply);
                self.terminals.input(conn, p, reply)
            }
            TerminalAttach::NAME => {
                let p = params_or_reply!(TerminalAttach, params, reply);
                let outlet = self.conns[&conn].outlet.clone();
                self.terminals.attach(conn, outlet, p, reply)
            }
            TerminalLabel::NAME => {
                reply.send(params_of::<TerminalLabel>(params).and_then(|p| self.terminals.label(p)))
            }
            EventsSubscribe::NAME => {
                let out = self.conns[&conn].out.clone();
                reply.send(Ok(self.terminals.subscribe(conn, out)))
            }
            TerminalDetach::NAME => reply.send(
                params_of::<TerminalDetach>(params)
                    .and_then(|p| self.terminals.detach(conn, p))
                    .map(|()| Empty {}),
            ),
            TerminalWait::NAME => {
                let p = params_or_reply!(TerminalWait, params, reply);
                self.terminals.wait(conn, p, reply, Instant::now())
            }
            SessionList::NAME => reply.send(Ok(self.terminals.sessions())),
            RestoreTake::NAME => reply.send(Ok(TakeResult {
                previous: self.terminals.take_previous(),
            })),
            CoreGet::NAME => reply.send(Ok(self.identity.info())),
            CoreRename::NAME => {
                reply.send(params_of::<CoreRename>(params).and_then(|p| self.identity.rename(p)))
            }
            SessionRename::NAME => reply.send(
                params_of::<SessionRename>(params).and_then(|p| self.terminals.rename_session(p)),
            ),
            TerminalStop::NAME => {
                let p = params_or_reply!(TerminalStop, params, reply);
                self.terminals.stop(p, reply)
            }
            CoreUpgrade::NAME => {
                let p = params_or_reply!(CoreUpgrade, params, reply);
                let Some(kept) = &self.kept else {
                    return reply.fail(RpcError::new(
                        ErrorKind::Internal,
                        "this core has nothing to hand over",
                    ));
                };
                reply.fail(self.terminals.hand_over(Path::new(&p.binary), kept))
            }
            _ => reply.fail(RpcError::new(
                ErrorKind::Internal,
                format!("{method} is in the schema but not served"),
            )),
        }
    }

    fn hello(&mut self, conn: ConnId, params: Value) -> Result<HelloResult, RpcError> {
        let params = params_of::<Hello>(params)?;
        if params.version != PROTOCOL_VERSION {
            return Err(RpcError::new(
                ErrorKind::Version,
                format!(
                    "protocol version {} is not supported; this core speaks {PROTOCOL_VERSION}",
                    params.version
                ),
            )
            .hint("upgrade whichever of the client and the core is older"));
        }
        if let Some(c) = self.conns.get_mut(&conn) {
            c.greeted = true;
        }
        Ok(HelloResult {
            version: PROTOCOL_VERSION,
            core_version: env!("CARGO_PKG_VERSION").to_string(),
        })
    }
}

fn discover() -> Value {
    serde_json::from_str(include_str!("../../../schema/openrpc.json"))
        .expect("schema/openrpc.json is valid JSON")
}

fn params_of<M: Method>(params: Value) -> Result<M::Params, RpcError> {
    let params = if params.is_null() {
        Value::Object(Default::default())
    } else {
        params
    };
    serde_json::from_value(params).map_err(|e| {
        RpcError::new(
            ErrorKind::Invalid,
            format!("bad params for {}: {e}", M::NAME),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc::{channel, Receiver};

    struct Client {
        hub: Hub,
        conn: ConnId,
        rx: Receiver<Outgoing>,
    }

    impl Client {
        fn new() -> Client {
            let mut hub = Hub::new(
                PathBuf::from("/nonexistent.sock"),
                channel().0,
                Saver::default(),
                Identity::load("test".into(), None),
            );
            let (out, rx) = channel();
            hub.handle(HubMsg::Connected {
                conn: 1,
                out,
                slots: Arc::default(),
            });
            Client { hub, conn: 1, rx }
        }

        fn send(&mut self, id: Option<Value>, method: &str, params: Value) {
            let request = Request {
                jsonrpc: JsonRpc,
                id,
                method: method.into(),
                params,
            };
            self.hub.handle(HubMsg::Request {
                conn: self.conn,
                request,
            });
        }

        fn call(&mut self, method: &str, params: Value) -> Outcome {
            self.send(Some(json!(7)), method, params);
            let Ok(Outgoing::Response(r)) = self.rx.try_recv() else {
                panic!("expected a reply");
            };
            assert_eq!(r.id, json!(7));
            r.outcome
        }

        fn greet(&mut self) {
            assert!(matches!(
                self.call("hello", json!({"version": PROTOCOL_VERSION})),
                Outcome::Result(_)
            ));
        }
    }

    fn kind(outcome: Outcome) -> ErrorKind {
        match outcome {
            Outcome::Error(e) => e.data.kind,
            Outcome::Result(v) => panic!("expected an error, got {v}"),
        }
    }

    #[test]
    fn discover_works_before_hello() {
        let mut c = Client::new();
        assert!(matches!(
            c.call("rpc.discover", json!({})),
            Outcome::Result(_)
        ));
    }

    #[test]
    fn hello_with_the_right_version_returns_both_versions() {
        let mut c = Client::new();
        let Outcome::Result(v) = c.call("hello", json!({"version": PROTOCOL_VERSION})) else {
            panic!("hello failed");
        };
        assert_eq!(v["version"], PROTOCOL_VERSION);
        assert_eq!(v["core_version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn hello_with_another_version_is_a_version_error_and_the_connection_stays() {
        let mut c = Client::new();
        assert_eq!(
            kind(c.call("hello", json!({"version": 99}))),
            ErrorKind::Version
        );
        c.greet();
    }

    #[test]
    fn hello_without_params_is_invalid() {
        let mut c = Client::new();
        assert_eq!(kind(c.call("hello", Value::Null)), ErrorKind::Invalid);
    }

    #[test]
    fn terminal_methods_before_hello_are_invalid_requests() {
        let mut c = Client::new();
        for name in METHODS.iter().filter(|m| m.starts_with("terminal.")) {
            assert_eq!(
                kind(c.call(name, json!({}))),
                ErrorKind::InvalidRequest,
                "{name}"
            );
        }
        c.greet();
    }

    #[test]
    fn unknown_methods_are_not_found() {
        let mut c = Client::new();
        c.greet();
        assert_eq!(kind(c.call("nope", json!({}))), ErrorKind::MethodNotFound);
    }

    #[test]
    fn a_notification_gets_no_reply() {
        let mut c = Client::new();
        c.send(None, "hello", json!({"version": PROTOCOL_VERSION}));
        assert!(c.rx.try_recv().is_err());
        assert!(matches!(
            c.call("rpc.discover", json!({})),
            Outcome::Result(_)
        ));
    }

    #[test]
    fn every_method_in_the_schema_is_served() {
        let mut c = Client::new();
        c.greet();
        for name in METHODS {
            if let Outcome::Error(e) = c.call(name, json!({})) {
                assert_ne!(e.data.kind, ErrorKind::MethodNotFound, "{name}");
                assert_ne!(e.data.kind, ErrorKind::Internal, "{name} is not served");
            }
        }
    }

    #[test]
    fn discover_returns_the_checked_in_document() {
        let mut c = Client::new();
        let Outcome::Result(v) = c.call("rpc.discover", json!({})) else {
            panic!("discover failed");
        };
        assert_eq!(v["openrpc"], discover()["openrpc"]);
        assert!(v["methods"].as_array().is_some_and(|m| !m.is_empty()));
    }

    #[test]
    fn subscribing_replies_with_the_terminals_and_label_needs_a_known_one() {
        let mut c = Client::new();
        c.greet();
        let Outcome::Result(v) = c.call("events.subscribe", json!({})) else {
            panic!("subscribe failed");
        };
        assert_eq!(v["terminals"], json!([]));
        assert_eq!(
            kind(c.call("terminal.label", json!({"id": "t9", "set": {"a": "1"}}))),
            ErrorKind::NotFound
        );
    }

    #[test]
    fn wait_needs_a_known_terminal_and_a_status_it_can_wait_for() {
        let mut c = Client::new();
        c.greet();
        assert_eq!(
            kind(c.call("terminal.wait", json!({"id": "t9", "status": ["idle"]}))),
            ErrorKind::NotFound
        );
        for status in [json!([]), json!(["sleeping"])] {
            let outcome = c.call("terminal.wait", json!({"id": "t9", "status": status}));
            assert_ne!(kind(outcome), ErrorKind::NotFound);
        }
    }

    #[test]
    fn a_disconnected_connection_is_forgotten() {
        let mut c = Client::new();
        c.hub.handle(HubMsg::Disconnected { conn: 1 });
        c.send(
            Some(json!(1)),
            "hello",
            json!({"version": PROTOCOL_VERSION}),
        );
        assert!(c.rx.try_recv().is_err());
    }
}
