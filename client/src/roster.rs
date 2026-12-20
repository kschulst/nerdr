//! The terminals and sessions of the core, kept up to date by its events, so no
//! view fetches the whole list again for every event.

use std::collections::HashMap;

use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::{self as proto, ListResult};

use crate::agent::Registered;
use crate::event::Event;
use crate::id::TerminalId;
use crate::terminal::Terminal;

/// What an event changed, so a view redraws only what it must.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    Terminal(TerminalId),
    Gone(TerminalId),
    Sessions,
}

/// Looks up Claude Code's registry on a pid. A parameter because the registry is
/// read from files, which the roster does not know about.
pub trait Registry {
    fn registered(&self, pid: u32) -> Option<Registered>;
}

impl<F: Fn(u32) -> Option<Registered>> Registry for F {
    fn registered(&self, pid: u32) -> Option<Registered> {
        self(pid)
    }
}

#[derive(Debug, Default)]
pub struct Roster {
    /// In the order they were made.
    terminals: Vec<Terminal>,
    sessions: Vec<Session>,
    /// Looked up when a Claude starts, changes foreground or reports a status,
    /// which is when Claude Code writes or rewrites its file.
    registered: HashMap<TerminalId, Registered>,
}

impl Roster {
    pub fn terminals(&self) -> &[Terminal] {
        &self.terminals
    }

    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn get(&self, id: &TerminalId) -> Option<&Terminal> {
        self.terminals.iter().find(|t| t.id == *id)
    }

    pub fn registered(&self, id: &TerminalId) -> Option<&Registered> {
        self.registered.get(id)
    }

    /// From `terminal.list` or `events.subscribe`.
    pub fn replace(&mut self, list: &ListResult, registry: &impl Registry) {
        self.sessions = list.sessions.clone();
        let before = std::mem::take(&mut self.terminals);
        self.terminals = list.terminals.iter().map(|t| Terminal::from_core(t, &self.sessions)).collect();
        for t in &mut self.terminals {
            if let Some(old) = before.iter().find(|o| o.id == t.id) {
                t.keep_since(old);
            }
        }
        self.terminals.sort_by(|a, b| a.id.cmp(&b.id));
        self.registered.clear();
        for i in 0..self.terminals.len() {
            self.look_up(i, registry);
        }
    }

    /// For the reply to `terminal.start`, which can arrive before or after the
    /// `started` event. Both give the same terminal.
    pub fn insert(&mut self, terminal: &proto::Terminal, registry: &impl Registry) -> Change {
        let new = Terminal::from_core(terminal, &self.sessions);
        let id = new.id.clone();
        let i = match self.terminals.binary_search_by(|t| t.id.cmp(&id)) {
            Ok(i) => {
                self.terminals[i] = new;
                i
            }
            Err(i) => {
                self.terminals.insert(i, new);
                i
            }
        };
        self.look_up(i, registry);
        Change::Terminal(id)
    }

    pub fn apply(&mut self, event: &Event, registry: &impl Registry) -> Change {
        match event {
            Event::Started(terminal) => self.insert(terminal, registry),
            Event::Removed(id) => match self.terminals.iter().position(|t| t.id == *id) {
                Some(i) => {
                    self.terminals.remove(i);
                    self.registered.remove(id);
                    Change::Gone(id.clone())
                }
                None => Change::Nothing,
            },
            Event::Session { id, name } => {
                match self.sessions.iter_mut().find(|s| id == s.id.as_str()) {
                    Some(session) => session.name.clone_from(name),
                    None => self.sessions.push(Session { id: id.to_string(), name: name.clone() }),
                }
                for t in self.terminals.iter_mut().filter(|t| t.session == *id) {
                    t.session_name.clone_from(name);
                }
                Change::Sessions
            }
            Event::SessionRemoved(id) => {
                self.sessions.retain(|s| *id != s.id.as_str());
                Change::Sessions
            }
            Event::Exited { id, exit } => self.change(id, |t| t.life = crate::terminal::Life::Exited(exit.clone())),
            Event::Title { id, title } => self.change(id, |t| t.title.clone_from(title)),
            Event::Cwd { id, folder } => self.change(id, |t| t.folder.clone_from(folder)),
            Event::Foreground { id, foreground } => {
                let change = self.change(id, |t| t.foreground = foreground.clone());
                self.look_up_id(id, registry);
                change
            }
            Event::Status { id, status } => {
                let change = self.change(id, |t| t.set_status(status.clone()));
                self.look_up_id(id, registry);
                change
            }
            Event::Labels { id, labels } => self.change(id, |t| t.set_labels(labels.clone())),
            Event::Size { id, cols, rows } => self.change(id, |t| (t.cols, t.rows) = (*cols, *rows)),
            Event::Screen(_) | Event::Bell(_) | Event::Clipboard { .. } | Event::Other { .. } => Change::Nothing,
        }
    }

    fn change(&mut self, id: &TerminalId, edit: impl FnOnce(&mut Terminal)) -> Change {
        let Some(t) = self.terminals.iter_mut().find(|t| t.id == *id) else {
            return Change::Nothing;
        };
        let before = t.clone();
        edit(t);
        if *t == before { Change::Nothing } else { Change::Terminal(id.clone()) }
    }

    /// Every terminal again, as when the registry has been read anew. True when one changed.
    pub fn look_up_all(&mut self, registry: &impl Registry) -> bool {
        let before = self.registered.clone();
        (0..self.terminals.len()).for_each(|i| self.look_up(i, registry));
        before != self.registered
    }

    fn look_up_id(&mut self, id: &TerminalId, registry: &impl Registry) {
        if let Some(i) = self.terminals.iter().position(|t| t.id == *id) {
            self.look_up(i, registry);
        }
    }

    /// Every terminal is looked up, not only those marked as Claudes: a `claude`
    /// started by hand in a shell tab is in the registry before it reports a
    /// status, and its conversation must not be started a second time. A miss
    /// clears the entry, so a conversation that has ended does not stay running.
    fn look_up(&mut self, i: usize, registry: &impl Registry) {
        let t = &self.terminals[i];
        match registry.registered(t.claude_pid()) {
            Some(found) => self.registered.insert(t.id.clone(), found),
            None => self.registered.remove(&t.id),
        };
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use nerdr_core_protocol::terminal::{Exit, Process, State, Status};
    use serde_json::json;

    use super::*;
    use crate::id::{ConversationId, SessionId};
    use crate::terminal::{Foreground, Labels, Life};
    use crate::time::Timestamp;

    fn proto_terminal(id: &str, session: &str) -> proto::Terminal {
        serde_json::from_value(json!({ "id": id, "session": session, "command": ["claude"], "cwd": "/a", "pid": 5,
                                       "cols": 80, "rows": 24, "labels": {}, "started": 1 }))
        .unwrap()
    }

    fn status(state: State) -> Status {
        Status { state, kind: None, message: None, title: None, app: Some("claude-code".into()), changed: 9 }
    }

    fn nobody(_: u32) -> Option<Registered> {
        None
    }

    fn roster_with(ids: &[&str]) -> Roster {
        let mut roster = Roster::default();
        roster.replace(
            &ListResult {
                terminals: ids.iter().map(|id| proto_terminal(id, "s1")).collect(),
                sessions: vec![Session { id: "s1".into(), name: "nerdr".into() }],
            },
            &nobody,
        );
        roster
    }

    fn t(id: &str) -> TerminalId {
        TerminalId::from(id)
    }

    #[test]
    fn replace_keeps_the_order_they_were_made_in() {
        let roster = roster_with(&["t10", "t2", "t9"]);
        let ids: Vec<_> = roster.terminals().iter().map(|t| t.id.to_string()).collect();
        assert_eq!(ids, ["t2", "t9", "t10"]);
        assert_eq!(roster.terminals()[0].session_name, "nerdr");
    }

    #[test]
    fn started_adds_the_terminal_in_order_and_twice_gives_one() {
        let mut roster = roster_with(&["t1", "t3"]);
        let started = Event::Started(Box::new(proto_terminal("t2", "s1")));
        assert_eq!(roster.apply(&started, &nobody), Change::Terminal(t("t2")));
        assert_eq!(roster.apply(&started, &nobody), Change::Terminal(t("t2")));
        let ids: Vec<_> = roster.terminals().iter().map(|t| t.id.to_string()).collect();
        assert_eq!(ids, ["t1", "t2", "t3"]);
    }

    #[test]
    fn exited_keeps_the_terminal_and_removed_takes_it_away() {
        let mut roster = roster_with(&["t1"]);
        let exit = Exit { code: Some(127), signal: None };
        assert_eq!(roster.apply(&Event::Exited { id: t("t1"), exit: exit.clone() }, &nobody), Change::Terminal(t("t1")));
        assert_eq!(roster.get(&t("t1")).unwrap().life, Life::Exited(exit));
        assert_eq!(roster.apply(&Event::Removed(t("t1")), &nobody), Change::Gone(t("t1")));
        assert!(roster.terminals().is_empty());
        assert_eq!(roster.apply(&Event::Removed(t("t1")), &nobody), Change::Nothing);
    }

    #[test]
    fn title_cwd_size_and_foreground_change_the_terminal() {
        let mut roster = roster_with(&["t1"]);
        roster.apply(&Event::Title { id: t("t1"), title: "✳ Fiks".into() }, &nobody);
        roster.apply(&Event::Cwd { id: t("t1"), folder: "/b".into() }, &nobody);
        roster.apply(&Event::Size { id: t("t1"), cols: 100, rows: 30 }, &nobody);
        let process = Process { pid: 9, name: "nvim".into() };
        roster.apply(&Event::Foreground { id: t("t1"), foreground: Foreground::of(Some(process.clone())) }, &nobody);
        let terminal = roster.get(&t("t1")).unwrap();
        assert_eq!((terminal.title.as_str(), terminal.folder.to_str(), terminal.cols, terminal.rows), ("✳ Fiks", Some("/b"), 100, 30));
        assert_eq!(terminal.foreground, Foreground::Program(process));
    }

    #[test]
    fn an_event_that_changes_nothing_says_so() {
        let mut roster = roster_with(&["t1"]);
        assert_eq!(roster.apply(&Event::Size { id: t("t1"), cols: 80, rows: 24 }, &nobody), Change::Nothing);
        assert_eq!(roster.apply(&Event::Title { id: t("t9"), title: "x".into() }, &nobody), Change::Nothing);
        assert_eq!(roster.apply(&Event::Bell(t("t1")), &nobody), Change::Nothing);
    }

    #[test]
    fn fewer_shells_running_in_the_background_is_not_news() {
        let mut roster = roster_with(&["t1"]);
        let running = |message: &str, changed| Some(Status { message: Some(message.into()), changed, ..status(State::Working) });
        roster.apply(&Event::Status { id: t("t1"), status: running("2 shells still running", 10) }, &nobody);
        roster.apply(&Event::Status { id: t("t1"), status: running("1 shell still running", 20) }, &nobody);
        assert_eq!(roster.get(&t("t1")).unwrap().status().unwrap().changed, 10);
        roster.apply(&Event::Status { id: t("t1"), status: running("Kjører cargo test", 30) }, &nobody);
        assert_eq!(roster.get(&t("t1")).unwrap().status().unwrap().changed, 30, "back at work");
    }

    #[test]
    fn status_makes_it_a_claude_and_labels_keep_it_one() {
        let mut roster = roster_with(&["t1"]);
        roster.apply(&Event::Status { id: t("t1"), status: Some(status(State::Working)) }, &nobody);
        assert!(roster.get(&t("t1")).unwrap().claude);
        let labels = Labels { seen: Some(Timestamp::from_millis(5)), ..Labels::default() };
        roster.apply(&Event::Labels { id: t("t1"), labels }, &nobody);
        let terminal = roster.get(&t("t1")).unwrap();
        assert!(terminal.claude);
        assert_eq!(terminal.labels.seen, Some(Timestamp::from_millis(5)));
        roster.apply(&Event::Status { id: t("t1"), status: None }, &nobody);
        assert!(!roster.get(&t("t1")).unwrap().claude);
    }

    #[test]
    fn a_status_after_exit_is_ignored() {
        let mut roster = roster_with(&["t1"]);
        roster.apply(&Event::Exited { id: t("t1"), exit: Exit { code: Some(0), signal: None } }, &nobody);
        assert_eq!(roster.apply(&Event::Status { id: t("t1"), status: Some(status(State::Done)) }, &nobody), Change::Nothing);
    }

    #[test]
    fn a_new_session_name_changes_every_terminal_in_the_session() {
        let mut roster = roster_with(&["t1", "t2"]);
        let renamed = Event::Session { id: SessionId::from("s1"), name: "nytt".into() };
        assert_eq!(roster.apply(&renamed, &nobody), Change::Sessions);
        assert!(roster.terminals().iter().all(|t| t.session_name == "nytt"));
        assert_eq!(roster.sessions(), [Session { id: "s1".into(), name: "nytt".into() }]);
    }

    #[test]
    fn a_new_session_comes_before_the_terminal_that_uses_its_name() {
        let mut roster = Roster::default();
        roster.apply(&Event::Session { id: SessionId::from("s7"), name: "ny".into() }, &nobody);
        roster.apply(&Event::Started(Box::new(proto_terminal("t1", "s7"))), &nobody);
        assert_eq!(roster.get(&t("t1")).unwrap().session_name, "ny");
        assert_eq!(roster.apply(&Event::SessionRemoved(SessionId::from("s7")), &nobody), Change::Sessions);
        assert!(roster.sessions().is_empty());
    }

    #[test]
    fn the_registry_is_looked_up_on_started_foreground_and_status() {
        let asked = RefCell::new(Vec::new());
        let registry = |pid: u32| {
            asked.borrow_mut().push(pid);
            Some(Registered { conversation: ConversationId::parse("abc").unwrap(), changed: None })
        };
        let mut roster = Roster::default();
        roster.apply(&Event::Started(Box::new(proto_terminal("t1", "s1"))), &registry);
        assert_eq!(*asked.borrow(), [5]);
        assert!(!roster.get(&t("t1")).unwrap().claude);
        assert_eq!(roster.registered(&t("t1")).unwrap().conversation, "abc");
        roster.apply(&Event::Status { id: t("t1"), status: Some(status(State::Working)) }, &registry);
        assert_eq!(*asked.borrow(), [5, 5]);
        let process = Process { pid: 9, name: "claude".into() };
        roster.apply(&Event::Foreground { id: t("t1"), foreground: Foreground::of(Some(process)) }, &registry);
        assert_eq!(*asked.borrow(), [5, 5, 9]);
        roster.apply(&Event::Removed(t("t1")), &registry);
        assert!(roster.registered(&t("t1")).is_none());
    }

    #[test]
    fn a_registry_miss_clears_what_was_found_before() {
        let mut roster = Roster::default();
        let found = |_| Some(Registered { conversation: ConversationId::parse("abc").unwrap(), changed: None });
        roster.apply(&Event::Started(Box::new(proto_terminal("t1", "s1"))), &nobody);
        roster.apply(&Event::Status { id: t("t1"), status: Some(status(State::Working)) }, &found);
        assert!(roster.registered(&t("t1")).is_some());
        roster.apply(&Event::Status { id: t("t1"), status: Some(status(State::Done)) }, &nobody);
        assert!(roster.registered(&t("t1")).is_none());
    }
}
