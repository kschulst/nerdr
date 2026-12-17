//! Messages from the core, and the list and connection they drive.

use std::collections::HashSet;

use gpui::{Context, Window};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{Empty, TerminalAttach, TerminalDetach, TerminalInput, TerminalList, TerminalLabel, TerminalStop};
use nerdr_core_protocol::screen::ScrollbackResult;
use nerdr_core_protocol::terminal::{AttachParams, IdParams, ListResult, Role, Terminal};
use nerdr_client::agent::Unseen;
use nerdr_client::id::{SessionId, TerminalId};
use nerdr_client::event::Event;
use nerdr_client::link::Message;
use nerdr_client::list::cards;
use nerdr_client::terminal::mark_seen;
use nerdr_client::repo::Repo;
use nerdr_client::time::Timestamp;

use crate::core::Pending;

use super::{Space, TerminalView};
use super::pane::{Edge, Pane};

impl TerminalView {
    pub(super) fn handle(&mut self, batch: Vec<Message>, window: &mut Window, cx: &mut Context<Self>) {
        for message in batch {
            match message {
                Message::Reply { id, result } => match (self.core.take(id), result) {
                    (Some(Pending::Start), Ok(v)) => match serde_json::from_value::<Terminal>(v) {
                        Ok(t) => {
                            let id = TerminalId::from(t.id);
                            if let Some(from) = self.editor_from.take() {
                                self.editor = Some((id.clone(), from));
                            }
                            if std::mem::take(&mut self.start_beside) {
                                self.add_beside(id, window);
                            } else {
                                self.switch_to(id, window);
                            }
                        }
                        Err(e) => self.error = Some(format!("Uventet svar på terminal.start: {e}")),
                    },
                    (Some(Pending::Attach), Ok(v)) => {
                        let Ok(t) = serde_json::from_value::<Terminal>(v) else { continue };
                        // A reply to an attach we have since switched away from.
                        let Some(i) = self.pane_of(&TerminalId::from(t.id)) else { continue };
                        self.panes[i].attached = true;
                        self.set_title(i, &t.title, window);
                        let focused = i == self.focused && window.is_window_active();
                        self.send_to(i, vec![InputEvent::Focus { focused }]);
                    }
                    (Some(Pending::List), reply) => {
                        self.listing = false;
                        if let Ok(list) = reply.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<ListResult>(v).map_err(|e| e.to_string())) {
                            let current = self.current().cloned();
                            let claude_code = &self.claude_code;
                            self.roster.replace(&list, &|pid| claude_code.registered(pid));
                            for t in self.roster.terminals().iter().filter(|t| t.exit().is_some() && t.labels.by_nerdr) {
                                self.core.call::<TerminalStop>(IdParams { id: t.id.to_string() }, None);
                            }
                            self.terminals =
                                cards(self.roster.terminals(), |t| Repo::read(&t.folder), current.as_ref().map(TerminalId::as_str), self.batches, Unseen::AsUnread, &mut self.pins, Timestamp::now());
                            let ids: HashSet<&TerminalId> = self.terminals.iter().flat_map(|c| std::iter::once(&c.id).chain(c.tabs.iter().map(|s| &s.id))).collect();
                            self.diffs.retain(|id, _| ids.contains(id));
                            self.diff_shown.retain(|id| ids.contains(id));
                            self.send_queued_comments();
                            self.show_asked_diffs(window, cx);
                            self.read_replies();
                            self.fit_space(window);
                        }
                        if std::mem::take(&mut self.list_stale) {
                            self.refresh_list();
                        } else if self.replace_on_next_list || self.choosing {
                            let new = std::mem::take(&mut self.choosing);
                            self.replace_on_next_list = false;
                            match self.terminals.first() {
                                Some(t) => self.switch_to(t.id.clone(), window),
                                None if new => {
                                    let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_else(|_| "/".into());
                                    self.start_shell(cwd, None, window, cx);
                                }
                                // The empty area offers a new session.
                                None => window.set_window_title("nerdr"),
                            }
                        }
                    }
                    (Some(Pending::Scrollback(id)), reply) => {
                        let Some(i) = self.pane_of(&id) else { continue };
                        match reply.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<ScrollbackResult>(v).map_err(|e| e.to_string())) {
                            Ok(rows) => {
                                let pane = &mut self.panes[i];
                                pane.history.receive(rows);
                                pane.scroll = pane.scroll.min(pane.max_scroll());
                            }
                            Err(e) => eprintln!("nerdr-app: terminal.scrollback: {e}"),
                        }
                    }
                    (Some(p), Err(e)) => {
                        let what = match p {
                            Pending::Start => "startet terminalen",
                            Pending::Attach => "koblet til terminalen",
                            Pending::List => "hentet terminalene",
                            Pending::Scrollback(_) => unreachable!("matched above"),
                        };
                        self.error = Some(format!("Fikk ikke {what}: {e}"));
                    }
                    (None, Err(e)) => eprintln!("nerdr-app: {e}"),
                    (None, Ok(_)) => {}
                },
                Message::Event(event) => self.notification(event, window, cx),
                Message::Invalid(line) => eprintln!("nerdr-app: {line}"),
                Message::Closed(why) => self.error = Some(why),
            }
        }
        cx.notify();
    }

    pub(super) fn notification(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let changes_list = match &event {
            Event::Screen(_) | Event::Bell(_) | Event::Size { .. } => false,
            Event::Other { method, .. } => method.starts_with("events."),
            _ => true,
        };
        if changes_list {
            self.refresh_list();
        }
        let (Event::Screen(_) | Event::Title { .. } | Event::Exited { .. } | Event::Removed(_)) = &event else { return };
        let id = match &event {
            Event::Screen(update) => TerminalId::from(update.id.as_str()),
            Event::Title { id, .. } | Event::Exited { id, .. } | Event::Removed(id) => id.clone(),
            _ => return,
        };
        let Some(i) = self.pane_of(&id) else { return };
        match event {
            Event::Screen(update) => {
                let top = self.panes[i].screen.top;
                self.panes[i].apply(*update);
                if self.panes[i].screen.top != top {
                    self.fetch_history(i);
                }
            }
            Event::Title { title, .. } => self.set_title(i, &title, window),
            Event::Exited { .. } | Event::Removed(_) => {
                let gone = self.take_pane(i);
                let back = match self.editor.take() {
                    Some((editor, back)) if editor == gone.id => self.pane_of(&back),
                    other => {
                        self.editor = other;
                        None
                    }
                };
                self.dragging = None;
                self.drop_target = None;
                if let Some(back) = back {
                    self.focused = back;
                } else if i < self.focused || self.focused >= self.panes.len() {
                    self.focused = self.focused.saturating_sub(1);
                }
                if self.panes.is_empty() {
                    match self.next_in_session(&gone.id) {
                        Some(id) => self.switch_to(id, window),
                        None => self.replace_on_next_list = true,
                    }
                } else {
                    self.focus_pane(self.focused, window);
                }
                self.refresh_list();
                cx.notify();
            }
            _ => {}
        }
    }

    /// Many events can come at once, so at most one list is asked for at a time.
    pub(super) fn refresh_list(&mut self) {
        if self.listing {
            self.list_stale = true;
        } else {
            self.listing = true;
            self.core.call::<TerminalList>(Empty {}, Some(Pending::List));
        }
    }

    /// To `id`, as a click on its row does: only the focus moves when it is shown already,
    /// and otherwise it takes the place of the one with the focus.
    pub fn switch_to(&mut self, id: TerminalId, window: &mut Window) {
        if let Some(c) = self.terminals.iter().find(|c| c.has(id.as_str())) {
            self.pins.enter(&self.terminals, c);
        }
        let space = self.card_of(&id).map_or_else(|| SessionId::from(id.as_str()), |c| c.session.clone());
        if self.space.as_ref() != Some(&space) {
            self.enter_space(space, window);
        }
        match self.pane_of(&id) {
            Some(i) => {
                self.focus.focus(window);
                self.focus_pane(i, window);
            }
            None => self.add_beside(id, window),
        }
    }

    /// Every terminal in the session, in the order of the list.
    fn members(&self, space: &SessionId) -> Vec<TerminalId> {
        let cards = self.terminals.iter().filter(|c| c.session == *space);
        let ids: Vec<TerminalId> = cards.flat_map(|c| std::iter::once(c.id.clone()).chain(c.tabs.iter().map(|s| s.id.clone()))).collect();
        if ids.is_empty() { vec![TerminalId::from(space.as_str())] } else { ids }
    }

    /// Leaves what is on the screen with the session it belongs to, and brings back the places
    /// `space` had its terminals in. One it did not have goes to the right.
    fn enter_space(&mut self, space: SessionId, window: &mut Window) {
        if let Some(old) = self.space.take()
            && let Some(focused) = self.current().cloned()
        {
            let panes = self.panes.iter().map(|p| (p.id.clone(), p.stacked)).collect();
            self.spaces.insert(old, Space { panes, focused, split: self.split, zoomed: self.zoomed });
        }
        let members = self.members(&space);
        self.space = Some(space.clone());
        let saved = self.spaces.remove(&space);
        let (mut panes, focus, split, zoomed) = match saved {
            Some(s) => (s.panes, s.focused, s.split, s.zoomed),
            None => (Vec::new(), TerminalId::from(space.as_str()), 0.5, false),
        };
        panes.retain(|(p, _)| members.contains(p));
        for m in &members {
            if !panes.iter().any(|(p, _)| p == m) {
                panes.push((m.clone(), false));
            }
        }
        let ids: Vec<TerminalId> = panes.iter().map(|(p, _)| p.clone()).collect();
        let focus = if ids.contains(&focus) { focus } else { ids[0].clone() };
        self.show(ids, &focus, window);
        for pane in &mut self.panes {
            pane.stacked = panes.iter().any(|(p, stacked)| *p == pane.id && *stacked);
        }
        if let Some(first) = self.panes.first_mut() {
            first.stacked = false;
        }
        self.split = split;
        self.zoomed = zoomed && self.panes.len() > 1;
    }

    /// A terminal that has come in the session since goes on the screen to the right.
    pub(super) fn fit_space(&mut self, window: &mut Window) {
        let Some(mut space) = self.space.clone() else { return };
        if !self.terminals.iter().any(|c| c.session == space) {
            let Some(session) = self.card_of(&TerminalId::from(space.as_str())).map(|c| c.session.clone()) else { return };
            self.space = Some(session.clone());
            space = session;
        }
        let new: Vec<TerminalId> = self.members(&space).into_iter().filter(|m| self.pane_of(m).is_none()).collect();
        if new.is_empty() {
            return;
        }
        let Some(focus) = self.current().cloned() else { return };
        let mut ids: Vec<TerminalId> = self.panes.iter().map(|p| p.id.clone()).collect();
        ids.extend(new);
        self.show(ids, &focus, window);
    }

    pub(super) fn add_beside(&mut self, id: TerminalId, window: &mut Window) {
        let mut ids: Vec<TerminalId> = self.panes.iter().map(|p| p.id.clone()).collect();
        ids.push(id.clone());
        self.zoomed = false;
        self.show(ids, &id, window);
    }

    /// Takes pane `i` out, and the first under it in its column takes its place at the top.
    fn take_pane(&mut self, i: usize) -> Pane {
        let pane = self.panes.remove(i);
        self.zoomed &= self.panes.len() > 1;
        if !pane.stacked
            && let Some(next) = self.panes.get_mut(i)
        {
            next.stacked = false;
        }
        pane
    }

    /// Moves pane `from` to the `edge` of pane `to`: a column of its own at the sides, and over
    /// or under it in its column.
    pub fn drop_pane(&mut self, from: usize, to: usize, edge: Edge, window: &mut Window) {
        if from == to || from >= self.panes.len() || to >= self.panes.len() {
            return;
        }
        let target = self.panes[to].id.clone();
        let mut pane = self.take_pane(from);
        let moved = pane.id.clone();
        let Some(to) = self.pane_of(&target) else { return };
        let head = (0..=to).rev().find(|&k| !self.panes[k].stacked).unwrap_or(0);
        let end = (to + 1..self.panes.len()).find(|&k| !self.panes[k].stacked).unwrap_or(self.panes.len());
        let at = match edge {
            Edge::Top => {
                pane.stacked = self.panes[to].stacked;
                self.panes[to].stacked = true;
                to
            }
            Edge::Bottom => {
                pane.stacked = true;
                to + 1
            }
            Edge::Left => {
                pane.stacked = false;
                head
            }
            Edge::Right => {
                pane.stacked = false;
                end
            }
        };
        self.panes.insert(at, pane);
        if let Some(i) = self.pane_of(&moved) {
            self.focus_pane(i, window);
        }
    }

    /// Keeps the panes that are in `ids` as they are, and attaches the rest.
    pub(super) fn show(&mut self, ids: Vec<TerminalId>, focus: &TerminalId, window: &mut Window) {
        self.focus.focus(window);
        let before = self.current().cloned();
        let mut old = std::mem::take(&mut self.panes);
        let places: Vec<(TerminalId, bool)> = old.iter().map(|p| (p.id.clone(), p.stacked)).collect();
        for pane in old.iter().filter(|p| !ids.contains(&p.id)) {
            if pane.since.elapsed() >= super::SEEN_AFTER {
                self.mark_seen(&pane.id);
            }
            if pane.attached {
                self.core.call::<TerminalDetach>(IdParams { id: pane.id.to_string() }, None);
            }
        }
        for (k, id) in ids.iter().enumerate() {
            let pane = match old.iter().position(|p| p.id == *id) {
                Some(at) => old.swap_remove(at),
                None => {
                    self.core.call::<TerminalAttach>(AttachParams { id: id.to_string(), role: Role::Control }, Some(Pending::Attach));
                    // In the place of one that goes, it takes its place in the column too.
                    let stacked = places.get(k).is_some_and(|(was, stacked)| *stacked && !ids.contains(was));
                    Pane { stacked, ..Pane::new(id.clone()) }
                }
            };
            self.panes.push(pane);
        }
        if let Some(first) = self.panes.first_mut() {
            first.stacked = false;
        }
        self.focused = self.pane_of(focus).unwrap_or(0);
        if before.as_ref() != Some(focus) {
            self.marked = None;
            if let Some(i) = before.and_then(|b| self.pane_of(&b)) {
                self.send_to(i, vec![InputEvent::Focus { focused: false }]);
            }
            self.focus_pane(self.focused, window);
        }
    }

    /// Keys go to pane `i`, and the window takes its title.
    pub(super) fn focus_pane(&mut self, i: usize, window: &mut Window) {
        if i >= self.panes.len() {
            return;
        }
        if i != self.focused {
            let old = self.focused;
            self.send_to(old, vec![InputEvent::Focus { focused: false }]);
            self.marked = None;
            self.focused = i;
        }
        let focused = window.is_window_active();
        self.send(vec![InputEvent::Focus { focused }]);
        let title = self.panes[i].title.clone();
        window.set_window_title(if title.is_empty() { "nerdr" } else { &title });
    }

    /// Where to go when the last terminal shown ends: from a shell back to the agent, and
    /// from the agent to a shell it leaves behind.
    fn next_in_session(&self, id: &TerminalId) -> Option<TerminalId> {
        let session = self.card_of(id)?.session.clone();
        self.members(&session).into_iter().find(|other| other != id && !self.stopping.contains(other))
    }

    /// So passing a card on the way to another does not leave it read. The clock starts again
    /// while a pane is behind the zoom or the window is in the background.
    pub(super) fn mark_dwelled(&mut self) {
        let looking: Vec<bool> = self.panes.iter().map(|p| self.active && self.showing(&p.id)).collect();
        let mut due = Vec::new();
        for (p, looking) in self.panes.iter_mut().zip(looking) {
            if !looking {
                p.since = std::time::Instant::now();
            } else if !p.seen_sent && p.since.elapsed() >= super::SEEN_AFTER {
                p.seen_sent = true;
                due.push(p.id.clone());
            }
        }
        due.iter().for_each(|id| self.mark_seen(id));
    }

    /// The same label the TUI sets, so both agree on what you have seen.
    pub(super) fn mark_seen(&mut self, id: &TerminalId) {
        self.core.call::<TerminalLabel>(mark_seen(id, Timestamp::now()), None);
    }

    pub(super) fn send(&mut self, events: Vec<InputEvent>) {
        self.send_to(self.focused, events);
    }

    pub(super) fn send_to(&mut self, i: usize, events: Vec<InputEvent>) {
        if let Some(pane) = self.panes.get(i).filter(|p| p.attached) {
            let id = pane.id.clone();
            self.core.call::<TerminalInput>(InputParams { id: id.to_string(), events }, None);
        }
    }

    pub(super) fn set_title(&mut self, i: usize, title: &str, window: &mut Window) {
        let Some(pane) = self.panes.get_mut(i) else { return };
        if title != pane.title {
            pane.title = title.to_string();
            if i == self.focused {
                window.set_window_title(if title.is_empty() { "nerdr" } else { title });
            }
        }
    }
}
