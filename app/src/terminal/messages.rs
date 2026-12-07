//! Messages from the core, and the list and connection they drive.

use std::collections::HashSet;

use gpui::{Context, Window};
use nerdr_core_protocol::input::{InputEvent, InputParams};
use nerdr_core_protocol::methods::{Empty, TerminalAttach, TerminalDetach, TerminalInput, TerminalList, TerminalLabel, TerminalStop};
use nerdr_core_protocol::screen::{Screen, ScreenParams};
use nerdr_core_protocol::terminal::{AttachParams, IdParams, LabelParams, ListResult, Role, Terminal};
use nerdr_kjerne::kobling::Melding;

use crate::agents;
use crate::core::Pending;

use super::TerminalView;

impl TerminalView {
    pub(super) fn handle(&mut self, batch: Vec<Melding>, window: &mut Window, cx: &mut Context<Self>) {
        for message in batch {
            match message {
                Melding::Svar { id, svar } => match (self.core.take(id), svar) {
                    (Some(Pending::Start), Ok(v)) => match serde_json::from_value::<Terminal>(v) {
                        Ok(t) => {
                            if let Some(from) = self.editor_from.take() {
                                self.editor = Some((t.id.clone(), from));
                            }
                            self.set_title(&t.title, window);
                            self.switch_to(t.id, window);
                        }
                        Err(e) => self.error = Some(format!("Uventet svar på terminal.start: {e}")),
                    },
                    (Some(Pending::Attach), Ok(v)) => {
                        let Ok(t) = serde_json::from_value::<Terminal>(v) else { continue };
                        // A reply to an attach we have since switched away from.
                        if self.id.as_deref() != Some(t.id.as_str()) {
                            continue;
                        }
                        self.attached = true;
                        self.set_title(&t.title, window);
                        self.send(vec![InputEvent::Focus { focused: window.is_window_active() }]);
                    }
                    (Some(Pending::List), reply) => {
                        self.listing = false;
                        if let Ok(list) = reply.map_err(|e| e.to_string()).and_then(|v| serde_json::from_value::<ListResult>(v).map_err(|e| e.to_string())) {
                            let (exited, running) = agents::from_list(list, self.id.as_deref(), &mut self.pinned);
                            for t in exited.into_iter().filter(|t| t.fra_nerdr) {
                                self.core.call::<TerminalStop>(IdParams { id: t.id }, None);
                            }
                            self.terminals = running;
                            let ids: HashSet<&str> = self.terminals.iter().map(|c| c.id.as_str()).collect();
                            self.diffs.retain(|id, _| ids.contains(id.as_str()));
                            self.diff_shown.retain(|id| ids.contains(id.as_str()));
                            self.send_queued_comments();
                            self.show_asked_diffs(window, cx);
                            self.remember_shell();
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
                                None => self.set_title("", window),
                            }
                        }
                    }
                    (Some(p), Err(e)) => {
                        let what = match p {
                            Pending::Start => "startet terminalen",
                            Pending::Attach => "koblet til terminalen",
                            Pending::List => "hentet terminalene",
                        };
                        self.error = Some(format!("Fikk ikke {what}: {e}"));
                    }
                    (None, Err(e)) => eprintln!("nerdr-app: {e}"),
                    (None, Ok(_)) => {}
                },
                Melding::Varsel(n) => self.notification(&n.method, n.params, window, cx),
                Melding::Ugyldig(line) => eprintln!("nerdr-app: {line}"),
                Melding::Lukket(why) => self.error = Some(why),
            }
        }
        cx.notify();
    }

    pub(super) fn notification(&mut self, method: &str, params: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        if method.starts_with("events.") && !matches!(method, "events.bell" | "events.size") {
            self.refresh_list();
        }
        let ours = |p: &serde_json::Value| p.get("id").and_then(|v| v.as_str()) == self.id.as_deref();
        if !ours(&params) {
            return;
        }
        match method {
            "terminal.screen" => {
                let Ok(update) = serde_json::from_value::<ScreenParams>(params) else { return };
                self.apply(update);
            }
            "events.title" => {
                if let Some(title) = params.get("title").and_then(|t| t.as_str()) {
                    self.set_title(title, window);
                }
            }
            "events.exited" | "events.removed" => {
                let back = match self.editor.take() {
                    Some((editor, back)) if self.id.as_ref() == Some(&editor) => Some(back),
                    other => {
                        self.editor = other;
                        None
                    }
                };
                let next = back.or_else(|| self.next_in_session());
                self.id = None;
                self.attached = false;
                match next {
                    Some(id) => self.switch_to(id, window),
                    None => self.replace_on_next_list = true,
                }
                self.refresh_list();
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn apply(&mut self, update: ScreenParams) {
        let redo_all = update.full || update.colors.is_some() || update.cols != self.screen.cols || update.modes.is_some_and(|m| m.reverse_video != self.screen.modes.reverse_video);
        if redo_all {
            self.cache.clear();
        } else {
            for line in &update.lines {
                if let Some(slot) = self.cache.get_mut(line.y as usize) {
                    *slot = None;
                }
            }
        }
        self.screen.apply(update);
        self.cache.resize(self.screen.rows.len(), None);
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

    pub fn switch_to(&mut self, id: String, window: &mut Window) {
        self.focus.focus(window);
        if self.id.as_deref() == Some(id.as_str()) {
            return;
        }
        if let Some(old) = self.id.take().filter(|_| self.attached) {
            self.mark_seen(&old);
            self.core.call::<TerminalDetach>(IdParams { id: old }, None);
        }
        self.mark_seen(&id);
        // The place it has now, before going in marks it as seen. Going between the agent
        // and its shells keeps the place it had when you came.
        if let Some(c) = self.card_of(&id)
            && self.pinned.as_ref().is_none_or(|(p, _)| *p != c.id)
        {
            self.pinned = Some((c.id.clone(), c.place()));
        }
        self.screen = Screen::default();
        self.cache.clear();
        self.attached = false;
        self.sent_size = None;
        self.marked = None;
        self.attach(id);
        self.remember_shell();
    }

    /// Where to go when the terminal you are in ends: from a shell back to the agent, and
    /// from the agent to a shell it leaves behind.
    fn next_in_session(&self) -> Option<String> {
        let id = self.id.as_deref()?;
        let c = self.card_of(id)?;
        let mut rest = std::iter::once(&c.id).chain(&c.shells);
        rest.find(|other| *other != id && !self.stopping.contains(*other)).cloned()
    }

    /// The same label the TUI sets, so both agree on what you have seen.
    pub(super) fn mark_seen(&mut self, id: &str) {
        let set = [(nerdr_kjerne::terminaler::SETT.to_string(), nerdr_kjerne::nå_ms().to_string())].into();
        self.core.call::<TerminalLabel>(LabelParams { id: id.to_string(), set, remove: Vec::new() }, None);
    }

    pub(super) fn attach(&mut self, id: String) {
        self.core.call::<TerminalAttach>(AttachParams { id: id.clone(), role: Role::Control }, Some(Pending::Attach));
        self.id = Some(id);
    }

    pub(super) fn send(&mut self, events: Vec<InputEvent>) {
        if let Some(id) = self.id.clone().filter(|_| self.attached) {
            self.core.call::<TerminalInput>(InputParams { id, events }, None);
        }
    }

    pub(super) fn set_title(&mut self, title: &str, window: &mut Window) {
        if title != self.title {
            self.title = title.to_string();
            window.set_window_title(if title.is_empty() { "nerdr" } else { title });
        }
    }
}
