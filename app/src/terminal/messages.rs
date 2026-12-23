//! Messages from the core, and the list and connection they drive.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{ClipboardItem, Context, Window};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{DisplaySet, Empty, EventsSubscribe, TerminalAttach, TerminalDetach, TerminalInput, TerminalList, TerminalLabel, TerminalStop};
use nerdr_core_protocol::screen::ScrollbackResult;
use nerdr_core_protocol::terminal::{AttachParams, IdParams, ListResult, Role, Terminal};
use nerdr_client::agent::Unseen;
use nerdr_client::id::{SessionId, TerminalId};
use nerdr_client::event::{Clipboard, Event};
use nerdr_client::roster::{Change, Roster};
use nerdr_client::link::{CloseReason, Message};
use nerdr_client::list::cards;
use nerdr_client::terminal::mark_seen;
use nerdr_client::time::Timestamp;

use crate::core::{Core, Pending};

use super::paint::display;

const FIND_CORE_AGAIN: Duration = Duration::from_secs(5);

use super::{Space, TerminalView};
use super::pane::{Edge, Pane};

impl TerminalView {
    pub(super) fn handle(&mut self, batch: Vec<Message>, window: &mut Window, cx: &mut Context<Self>) {
        for message in batch {
            match message {
                Message::Reply { id, result } => match (self.core.take(id), result) {
                    (Some(Pending::Start), Ok(v)) => match serde_json::from_value::<Terminal>(v) {
                        Ok(t) => {
                            let disk = &self.disk;
                            self.roster.insert(&t, &|pid| disk.registered(pid));
                            self.rebuild_cards(window, cx);
                            let id = TerminalId::from(t.id);
                            if let Some(from) = self.editor_from.take() {
                                self.editor = Some((id.clone(), from));
                            }
                            if std::mem::take(&mut self.start_beside) {
                                self.add_beside(id, window, cx);
                            } else {
                                self.switch_to(id, window, cx);
                            }
                        }
                        Err(e) => self.error = Some(format!("Uventet svar på terminal.start: {e}")),
                    },
                    (Some(Pending::Attach(was)), Ok(v)) => {
                        let Ok(t) = serde_json::from_value::<Terminal>(v) else { continue };
                        if was.is_some_and(|pid| pid != t.pid) {
                            self.error = Some(close_text(&CloseReason::CoreClosed));
                            continue;
                        }
                        // A reply to an attach we have since switched away from.
                        let Some(i) = self.pane_of(&TerminalId::from(t.id)) else { continue };
                        self.panes[i].attached = true;
                        self.set_title(i, &t.title, window);
                        let focused = i == self.focused && window.is_window_active();
                        self.send_to(i, vec![InputEvent::Focus { focused }]);
                    }
                    (Some(Pending::List | Pending::Subscribe), reply) => {
                        self.listing = false;
                        if let Ok(list) = reply.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<ListResult>(v).map_err(|e| e.to_string())) {
                            let disk = &self.disk;
                            self.roster.replace(&list, &|pid| disk.registered(pid));
                            let finished: Vec<TerminalId> = self.roster.terminals().iter().map(|t| t.id.clone()).collect();
                            finished.iter().for_each(|id| self.stop_if_finished(id));
                            self.rebuild_cards(window, cx);
                        }
                        if std::mem::take(&mut self.list_stale) {
                            self.refresh_list();
                        } else if self.choosing && !self.restoring {
                            self.choosing = false;
                            self.pick_first(window, cx);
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
                            Pending::Attach(_) => "koblet til terminalen",
                            Pending::List | Pending::Subscribe => "hentet terminalene",
                            Pending::Scrollback(_) => unreachable!("matched above"),
                        };
                        self.error = Some(format!("Fikk ikke {what}: {e}"));
                    }
                    (None, Err(e)) => eprintln!("nerdr-app: {e}"),
                    (None, Ok(_)) => {}
                },
                Message::Event(event) => self.notification(event, window, cx),
                Message::Invalid(line) => eprintln!("nerdr-app: {line}"),
                Message::Closed(why) => self.core_closed(why, window, cx),
            }
        }
        if self.cards_stale {
            self.rebuild_cards(window, cx);
        }
        self.read_disk(window, cx);
        cx.notify();
    }

    /// A core that upgraded itself closes every connection and listens again on the same
    /// socket within milliseconds, with the same terminals.
    fn core_closed(&mut self, why: CloseReason, window: &mut Window, cx: &mut Context<Self>) {
        let again = self.core.again();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let end = Instant::now() + FIND_CORE_AGAIN;
                    loop {
                        match again.connect() {
                            Ok(Some(core)) => return Some(core),
                            _ if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
                            _ => return None,
                        }
                    }
                })
                .await;
            let _ = this.update_in(cx, |view, window, cx| {
                match found {
                    Some(core) => view.connected_again(core, window),
                    None => view.error = Some(close_text(&why)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn connected_again(&mut self, core: Core, window: &mut Window) {
        self.core = core;
        self.listing = false;
        self.error = None;
        self.core.call::<DisplaySet>(display(self.theme, &self.metrics, window), None);
        self.core.call::<EventsSubscribe>(Empty {}, Some(Pending::Subscribe));
        for pane in &mut self.panes {
            pane.attached = false;
            let was = self.roster.get(&pane.id).map(|t| t.pid);
            self.core.call::<TerminalAttach>(AttachParams { id: pane.id.to_string(), role: Role::Control }, Some(Pending::Attach(was)));
        }
    }

    pub(super) fn notification(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if let Event::Clipboard { id, clipboard, text } = event {
            self.program_copied(&id, clipboard, text, cx);
            return;
        }
        if needs_list(&self.roster, &event) {
            self.refresh_list();
        }
        // The pane that goes away finds its session through the cards, so they have to
        // reflect the events before this one first.
        if self.cards_stale && matches!(event, Event::Exited { .. } | Event::Removed(_)) {
            self.rebuild_cards(window, cx);
        }
        let disk = &self.disk;
        let change = self.roster.apply(&event, &|pid| disk.registered(pid));
        if let Change::Terminal(id) = &change {
            self.stop_if_finished(id);
        }
        let pick = self.pane_event(event, window, cx);
        if pick {
            self.rebuild_cards(window, cx);
            self.pick_first(window, cx);
        } else if change != Change::Nothing {
            // Built once after the batch, since a flood of events would repeat the reads.
            self.cards_stale = true;
        }
    }

    /// Only from a terminal on screen, so one in the background cannot swap out what the user
    /// copied.
    fn program_copied(&mut self, id: &TerminalId, clipboard: Clipboard, text: String, cx: &mut Context<Self>) {
        if self.pane_of(id).is_none() {
            return;
        }
        match clipboard {
            Clipboard::Standard => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            Clipboard::Primary => cx.write_to_primary(ClipboardItem::new_string(text)),
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            Clipboard::Primary => {}
        }
    }

    /// The panes follow the events that concern them. True when the last pane is gone with
    /// nothing in its session to go to, so the first card should take its place once the
    /// cards have been rebuilt.
    fn pane_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Event::Screen(_) | Event::Title { .. } | Event::Exited { .. } | Event::Removed(_)) = &event else { return false };
        let id = match &event {
            Event::Screen(update) => TerminalId::from(update.id.as_str()),
            Event::Title { id, .. } | Event::Exited { id, .. } | Event::Removed(id) => id.clone(),
            _ => return false,
        };
        let Some(i) = self.pane_of(&id) else { return false };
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
                cx.notify();
                if self.panes.is_empty() {
                    match self.next_in_session(&gone.id) {
                        Some(id) => self.switch_to(id, window, cx),
                        None => return true,
                    }
                } else {
                    self.focus_pane(self.focused, window);
                }
            }
            _ => {}
        }
        false
    }

    /// The cards are built from the roster, so this is all an event or a changed setting needs.
    pub(super) fn rebuild_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cards_stale = false;
        for label in nerdr_client::restore::conversation_labels(&self.roster) {
            let read = self.roster.get(&TerminalId::from(label.id.as_str())).is_some_and(|t| self.disk.knows(t.claude_pid()));
            if read {
                self.core.call::<TerminalLabel>(label, None);
            }
        }
        let current = self.current().cloned();
        self.pins.inbox = self.layout == nerdr_client::list::Layout::Inbox;
        self.pins.linger = self.linger;
        if self.holds_cards() {
            self.pins.hold(&self.terminals);
        } else {
            self.pins.release();
        }
        let disk = &self.disk;
        self.terminals =
            cards(self.roster.terminals(), |t| disk.repo(&t.folder), current.as_ref().map(TerminalId::as_str), self.batches, Unseen::AsUnread, &mut self.pins, Timestamp::now());
        let ids: HashSet<&TerminalId> = self.terminals.iter().flat_map(|c| std::iter::once(&c.id).chain(c.tabs.iter().map(|s| &s.id))).collect();
        self.diffs.retain(|id, _| ids.contains(id));
        self.diff_shown.retain(|id| ids.contains(id));
        self.send_queued_comments();
        self.show_asked_diffs(window, cx);
        self.read_replies();
        self.fit_space(window, cx);
        self.read_disk(window, cx);
    }

    /// The core keeps a terminal that exited until it is stopped, and nerdr started this one.
    fn stop_if_finished(&mut self, id: &TerminalId) {
        if self.roster.get(id).is_some_and(|t| t.exit().is_some() && t.labels.by_nerdr) {
            self.core.call::<TerminalStop>(IdParams { id: id.to_string() }, None);
        }
    }

    /// To the top card. An empty core gets no shell: the empty area offers a new session, and
    /// the field at the top of the list starts a Claude.
    fn pick_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.terminals.first() {
            Some(t) => self.switch_to(t.id.clone(), window, cx),
            None => window.set_window_title("nerdr"),
        }
    }

    /// A fallback for when the roster may be out of step with the core. Many events can come
    /// at once, so at most one list is asked for at a time.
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
    pub fn switch_to(&mut self, id: TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.terminals.iter().find(|c| c.has(id.as_str())) {
            self.pins.enter(&self.terminals, c, nerdr_client::time::Timestamp::now());
        }
        let space = self.card_of(&id).map_or_else(|| SessionId::from(id.as_str()), |c| c.session.clone());
        if self.space.as_ref() != Some(&space) {
            self.enter_space(space, window, cx);
        }
        match self.pane_of(&id) {
            Some(i) => {
                self.focus.focus(window, cx);
                self.focus_pane(i, window);
            }
            None => self.add_beside(id, window, cx),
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
    fn enter_space(&mut self, space: SessionId, window: &mut Window, cx: &mut Context<Self>) {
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
        self.show(ids, &focus, window, cx);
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
    pub(super) fn fit_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.show(ids, &focus, window, cx);
    }

    pub(super) fn add_beside(&mut self, id: TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        let mut ids: Vec<TerminalId> = self.panes.iter().map(|p| p.id.clone()).collect();
        ids.push(id.clone());
        self.zoomed = false;
        self.show(ids, &id, window, cx);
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
    pub(super) fn show(&mut self, ids: Vec<TerminalId>, focus: &TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        let ids = distinct(ids);
        self.focus.focus(window, cx);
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
                    self.core.call::<TerminalAttach>(AttachParams { id: id.to_string(), role: Role::Control }, Some(Pending::Attach(None)));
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

/// An event the roster cannot follow: a kind of event it does not know, or one about a
/// terminal it does not have.
pub(super) fn needs_list(roster: &Roster, event: &Event) -> bool {
    match event {
        Event::Other { method, .. } => method.starts_with("events."),
        Event::Exited { id, .. }
        | Event::Title { id, .. }
        | Event::Cwd { id, .. }
        | Event::Foreground { id, .. }
        | Event::Status { id, .. }
        | Event::Labels { id, .. }
        | Event::Size { id, .. } => roster.get(id).is_none(),
        Event::Started(_) | Event::Removed(_) | Event::Session { .. } | Event::SessionRemoved(_) | Event::Screen(_) | Event::Bell(_) | Event::Clipboard { .. } => false,
    }
}

/// A Claude nerdr started stays «starting» until it reports a status or a minute has gone,
/// and the second is not an event, so the cards need a rebuild when the time is up.
pub(crate) fn starting_is_over(roster: &Roster, cards: &[nerdr_client::list::Card], now: Timestamp) -> bool {
    cards.iter().any(|c| c.badge == Some(nerdr_client::agent::Badge::Starting) && roster.get(&c.id).is_some_and(|t| !t.is_starting(now)))
}

/// A terminal started beside is in the session by the time its reply is handled, so
/// `fit_space` and `add_beside` both ask for it.
fn distinct(ids: Vec<TerminalId>) -> Vec<TerminalId> {
    let mut seen = HashSet::new();
    ids.into_iter().filter(|id| seen.insert(id.clone())).collect()
}

fn close_text(why: &CloseReason) -> String {
    match why {
        CloseReason::CoreClosed => "Kjernen lukket tilkoblingen".to_string(),
        CloseReason::ReadFailed(error) => format!("Leste ikke fra kjernen: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use nerdr_client::agent::Badge;
    use nerdr_core_protocol::terminal::ListResult;
    use serde_json::json;

    use super::*;

    fn list(started: u64) -> ListResult {
        serde_json::from_value(json!({
            "terminals": [{ "id": "t1", "session": "s1", "command": ["claude"], "cwd": "/a", "pid": 5, "cols": 80, "rows": 24,
                            "labels": { "nerdr.startet": "1", "nerdr.claude": "1" }, "started": started }],
            "sessions": [{ "id": "s1", "name": "a" }],
        }))
        .unwrap()
    }

    fn roster(started: u64) -> Roster {
        let mut roster = Roster::default();
        roster.replace(&list(started), &|_: u32| None);
        roster
    }

    #[test]
    fn an_event_on_a_known_terminal_needs_no_list() {
        let roster = roster(1);
        let id = TerminalId::from("t1");
        assert!(!needs_list(&roster, &Event::Title { id: id.clone(), title: "x".into() }));
        assert!(!needs_list(&roster, &Event::Size { id, cols: 1, rows: 1 }));
        assert!(!needs_list(&roster, &Event::Removed(TerminalId::from("t9"))));
    }

    #[test]
    fn an_event_on_an_unknown_terminal_or_of_an_unknown_kind_needs_a_list() {
        let roster = roster(1);
        assert!(needs_list(&roster, &Event::Title { id: TerminalId::from("t9"), title: "x".into() }));
        let other = |method: &str| Event::Other { method: method.into(), params: json!({}) };
        assert!(needs_list(&roster, &other("events.new_thing")));
        assert!(!needs_list(&roster, &other("something.else")));
    }

    #[test]
    fn starting_is_over_when_the_minute_is_up_and_not_before() {
        let now = Timestamp::now();
        let roster = roster(now.millis());
        let at = |now| cards(roster.terminals(), |_| None, None, false, Unseen::AsUnread, &mut Default::default(), now);
        let early = at(now);
        assert_eq!(early[0].badge, Some(Badge::Starting));
        assert!(!starting_is_over(&roster, &early, now));
        let later = Timestamp::from_millis(now.millis() + 61_000);
        assert!(starting_is_over(&roster, &early, later));
        assert!(!starting_is_over(&roster, &at(later), later));
    }

    #[test]
    fn a_terminal_asked_for_twice_gets_one_pane() {
        let ids = |s: &[&str]| s.iter().map(|&id| TerminalId::from(id)).collect::<Vec<_>>();
        assert_eq!(distinct(ids(&["t1", "t2", "t1", "t3", "t2"])), ids(&["t1", "t2", "t3"]));
    }

    #[test]
    fn a_closed_connection_is_written_in_norwegian() {
        assert_eq!(close_text(&CloseReason::CoreClosed), "Kjernen lukket tilkoblingen");
        let failed = CloseReason::ReadFailed(std::io::Error::other("brutt"));
        assert_eq!(close_text(&failed), "Leste ikke fra kjernen: brutt");
    }
}
