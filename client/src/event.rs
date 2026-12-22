//! What the core sends without being asked, read once into nerdr's types.

use std::path::PathBuf;

use nerdr_core_protocol::methods::{
    EventBell, EventClipboard, EventCwd, EventExited, EventForeground, EventLabels, EventRemoved, EventSession, EventSessionRemoved,
    EventSize, EventStarted, EventStatus, EventTitle, TerminalScreen,
};
pub use nerdr_core_protocol::events::Clipboard;
use nerdr_core_protocol::rpc::Notification;
use nerdr_core_protocol::screen::ScreenParams;
use nerdr_core_protocol::terminal::{self as proto, Exit, Status};
use nerdr_core_protocol::NotificationType;
use serde::Deserialize;
use serde_json::Value;

use crate::id::{SessionId, TerminalId};
use crate::terminal::{Foreground, Labels};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Screen(Box<ScreenParams>),
    /// The whole terminal. It is in the protocol's type, since its session name
    /// comes from the sessions the receiver holds.
    Started(Box<proto::Terminal>),
    Exited { id: TerminalId, exit: Exit },
    Removed(TerminalId),
    Title { id: TerminalId, title: String },
    Cwd { id: TerminalId, folder: PathBuf },
    Foreground { id: TerminalId, foreground: Foreground },
    /// `None` when the program cleared its status.
    Status { id: TerminalId, status: Option<Status> },
    Labels { id: TerminalId, labels: Labels },
    Size { id: TerminalId, cols: u16, rows: u16 },
    /// A new session, or a new name for one.
    Session { id: SessionId, name: String },
    SessionRemoved(SessionId),
    Bell(TerminalId),
    Clipboard { id: TerminalId, clipboard: Clipboard, text: String },
    /// From a newer core, or with params this client cannot read. Both are
    /// ignored, as the core may add notifications.
    Other { method: String, params: Value },
}

impl Event {
    pub fn parse(notification: Notification) -> Event {
        Event::known(&notification)
            .unwrap_or(Event::Other { method: notification.method, params: notification.params })
    }

    fn known(n: &Notification) -> Option<Event> {
        fn read<N: NotificationType>(n: &Notification) -> Option<N::Params> {
            N::Params::deserialize(&n.params).ok()
        }
        let id = |id: &str| TerminalId::from(id);
        Some(match n.method.as_str() {
            TerminalScreen::NAME => Event::Screen(Box::new(read::<TerminalScreen>(n)?)),
            EventStarted::NAME => Event::Started(Box::new(read::<EventStarted>(n)?)),
            EventExited::NAME => {
                let e = read::<EventExited>(n)?;
                Event::Exited { id: id(&e.id), exit: e.exit }
            }
            EventRemoved::NAME => Event::Removed(id(&read::<EventRemoved>(n)?.id)),
            EventTitle::NAME => {
                let e = read::<EventTitle>(n)?;
                Event::Title { id: id(&e.id), title: e.title }
            }
            EventCwd::NAME => {
                let e = read::<EventCwd>(n)?;
                Event::Cwd { id: id(&e.id), folder: PathBuf::from(e.cwd) }
            }
            EventForeground::NAME => {
                let e = read::<EventForeground>(n)?;
                Event::Foreground { id: id(&e.id), foreground: Foreground::of(Some(e.foreground)) }
            }
            EventStatus::NAME => {
                let e = read::<EventStatus>(n)?;
                Event::Status { id: id(&e.id), status: e.status }
            }
            EventLabels::NAME => {
                let e = read::<EventLabels>(n)?;
                Event::Labels { id: id(&e.id), labels: Labels::parse(&e.labels) }
            }
            EventSize::NAME => {
                let e = read::<EventSize>(n)?;
                Event::Size { id: id(&e.id), cols: e.cols, rows: e.rows }
            }
            EventSession::NAME => {
                let s = read::<EventSession>(n)?;
                Event::Session { id: SessionId::from(s.id), name: s.name }
            }
            EventSessionRemoved::NAME => Event::SessionRemoved(SessionId::from(read::<EventSessionRemoved>(n)?.id)),
            EventBell::NAME => Event::Bell(id(&read::<EventBell>(n)?.id)),
            EventClipboard::NAME => {
                let e = read::<EventClipboard>(n)?;
                Event::Clipboard { id: id(&e.id), clipboard: e.clipboard, text: e.text }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use nerdr_core_protocol::rpc::JsonRpc;
    use nerdr_core_protocol::terminal::{Process, State};
    use serde_json::json;

    use super::*;
    use crate::time::Timestamp;

    fn parse(method: &str, params: Value) -> Event {
        Event::parse(Notification { jsonrpc: JsonRpc, method: method.into(), params })
    }

    fn t1() -> TerminalId {
        TerminalId::from("t1")
    }

    #[test]
    fn each_event_gets_its_own_variant() {
        let started = json!({ "id": "t1", "session": "s1", "command": ["claude"], "cwd": "/a", "pid": 5,
                              "cols": 80, "rows": 24, "labels": {}, "started": 1 });
        assert!(matches!(parse("events.started", started), Event::Started(t) if t.id == "t1" && t.session == "s1"));
        assert_eq!(
            parse("events.exited", json!({ "id": "t1", "exit": { "code": 127 } })),
            Event::Exited { id: t1(), exit: Exit { code: Some(127), signal: None } }
        );
        assert_eq!(parse("events.removed", json!({ "id": "t1" })), Event::Removed(t1()));
        assert_eq!(
            parse("events.title", json!({ "id": "t1", "title": "✳ Fiks" })),
            Event::Title { id: t1(), title: "✳ Fiks".into() }
        );
        assert_eq!(
            parse("events.cwd", json!({ "id": "t1", "cwd": "/a/b" })),
            Event::Cwd { id: t1(), folder: "/a/b".into() }
        );
        assert_eq!(
            parse("events.foreground", json!({ "id": "t1", "foreground": { "pid": 9, "name": "-zsh" } })),
            Event::Foreground { id: t1(), foreground: Foreground::Shell(Process { pid: 9, name: "-zsh".into() }) }
        );
        assert!(matches!(
            parse("events.status", json!({ "id": "t1", "status": { "state": "blocked", "changed": 3 } })),
            Event::Status { status: Some(Status { state: State::Blocked, changed: 3, .. }), .. }
        ));
        assert_eq!(parse("events.status", json!({ "id": "t1" })), Event::Status { id: t1(), status: None });
        assert!(matches!(
            parse("events.labels", json!({ "id": "t1", "labels": { "nerdr.sett": "5" } })),
            Event::Labels { labels: Labels { seen: Some(s), .. }, .. } if s == Timestamp::from_millis(5)
        ));
        assert_eq!(
            parse("events.size", json!({ "id": "t1", "cols": 100, "rows": 30 })),
            Event::Size { id: t1(), cols: 100, rows: 30 }
        );
        assert_eq!(
            parse("events.session", json!({ "id": "s2", "name": "nerdr" })),
            Event::Session { id: SessionId::from("s2"), name: "nerdr".into() }
        );
        assert_eq!(parse("events.session_removed", json!({ "id": "s2" })), Event::SessionRemoved(SessionId::from("s2")));
        assert_eq!(parse("events.bell", json!({ "id": "t1" })), Event::Bell(t1()));
        assert_eq!(
            parse("events.clipboard", json!({ "id": "t1", "clipboard": "primary", "text": "ord" })),
            Event::Clipboard { id: t1(), clipboard: Clipboard::Primary, text: "ord".into() }
        );
        assert!(matches!(
            parse("terminal.screen", json!({ "id": "t1", "cols": 80, "rows": 24, "top": 0 })),
            Event::Screen(s) if s.id == "t1"
        ));
    }

    #[test]
    fn an_unknown_event_or_unreadable_params_are_other() {
        assert!(matches!(parse("events.new_thing", json!({ "id": "t1" })), Event::Other { method, .. } if method == "events.new_thing"));
        assert!(matches!(parse("events.title", json!({ "id": 3 })), Event::Other { params, .. } if params == json!({ "id": 3 })));
    }
}
