//! Spaces: a nerdr-core each, and the window shows one at a time, so nothing from the others
//! is on the screen. Each has its own `TerminalView`, made the first time you go there and
//! kept, so it has the cards you left it with.

use gpui::{App, Context, Entity, FocusHandle, Focusable, IntoElement, Keystroke, Render, Subscription, Window, div, prelude::*};

use std::io;

use nerdr_client::{cores, link};

use crate::core;
use crate::settings::{self, Saved};
use crate::terminal::{Target, TerminalView};

const KEY: &str = "spaces";
const ACTIVE_KEY: &str = "space";
/// How long the spaces stay on the screen after you go to another.
pub const SWITCHING: std::time::Duration = std::time::Duration::from_millis(1500);

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    /// The core's `NERDR_CORE_SESSION`.
    pub id: String,
    /// The core's name, which it keeps itself, so the CLI shows the same.
    pub label: Option<String>,
}

impl Space {
    fn shown(&self, first: bool) -> String {
        match &self.label {
            Some(label) => label.clone(),
            None if first => "main".into(),
            None => self.id.clone(),
        }
    }
}

/// What the list shows of the spaces, and the name being written.
#[derive(Default)]
pub struct Bar {
    pub labels: Vec<String>,
    pub active: usize,
    pub naming: Option<Naming>,
    /// Until the next time you go to a space, so a core that would not start does not cover
    /// the cards.
    pub error: Option<String>,
    pub switched: Option<std::time::Instant>,
    /// Asked whether to close the space this view has.
    pub closing: bool,
    /// The list of spaces under the field is open.
    pub menu: bool,
}

impl Bar {
    pub fn switching(&self) -> bool {
        self.switched.is_some_and(|t| t.elapsed() < SWITCHING)
    }
}

pub struct Naming {
    pub text: String,
    /// Which space gets the name, or a new one.
    pub space: Option<usize>,
}

pub enum Event {
    Go(usize),
    Name(Option<usize>, String),
    /// Goes there and asks, so the question has the terminals of that space to count.
    AskClose(usize),
    /// Its terminals are stopped, and then its core.
    Close(usize),
}

/// A test core's spaces are kept apart from the user's.
fn key(base: &str) -> String {
    keyed(KEY, base)
}

/// Kept apart as the list is, or a test app would open its own space in the user's app.
fn active_key(base: &str) -> String {
    keyed(ACTIVE_KEY, base)
}

fn keyed(key: &str, base: &str) -> String {
    if base == "default" { key.to_string() } else { format!("{key}-{base}") }
}

/// The ids in the order of the list. Before the names were the core's, an entry was
/// `name:suffix`, and the name is then given to the core when it starts.
pub fn parse(value: Option<&str>, base: &str) -> Vec<Space> {
    let mut spaces = vec![Space { id: base.to_string(), label: None }];
    for entry in value.unwrap_or_default().split(',') {
        let space = match entry.split_once(':') {
            Some((label, suffix)) => {
                let label = clean_label(label);
                Space { id: old_session(base, suffix.trim()), label: (!label.is_empty()).then_some(label) }
            }
            None => Space { id: entry.trim().to_string(), label: None },
        };
        if !nerdr_core_protocol::paths::is_session(&space.id) {
            continue;
        }
        match spaces.iter_mut().find(|s| s.id == space.id) {
            Some(known) => known.label = known.label.take().or(space.label),
            None => spaces.push(space),
        }
    }
    spaces
}

pub fn write(spaces: &[Space]) -> String {
    spaces.iter().skip(1).map(|s| s.id.as_str()).collect::<Vec<_>>().join(",")
}

/// The core an entry from before the names were the core's has.
fn old_session(base: &str, suffix: &str) -> String {
    match (base, suffix) {
        (base, "") => base.to_string(),
        ("default", suffix) => suffix.to_string(),
        (base, suffix) => format!("{base}-{suffix}"),
    }
}

/// So the name fits in the field over the list together with the search.
const MAX_LABEL: usize = 16;

/// The labels are kept apart by commas and colons in the settings file.
pub fn clean_label(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !matches!(c, ',' | ':') && !c.is_control()).collect();
    kept.trim().chars().take(MAX_LABEL).collect::<String>().trim_end().to_string()
}

pub enum Typed {
    Close,
    Done(String),
    Changed,
    Unused,
}

impl Naming {
    pub fn key(&mut self, k: &Keystroke) -> Typed {
        let m = &k.modifiers;
        match k.key.as_str() {
            "escape" => Typed::Close,
            "enter" => Typed::Done(clean_label(&self.text)),
            "backspace" => {
                self.text.pop();
                Typed::Changed
            }
            _ if m.control || m.platform => Typed::Unused,
            _ => match &k.key_char {
                Some(_) if self.text.chars().count() >= MAX_LABEL => Typed::Changed,
                Some(c) => {
                    self.text.extend(c.chars().filter(|c| !matches!(c, ',' | ':') && !c.is_control()));
                    Typed::Changed
                }
                None => Typed::Unused,
            },
        }
    }
}

pub struct Workspaces {
    spaces: Vec<Space>,
    views: Vec<Option<Entity<TerminalView>>>,
    active: usize,
    /// The core the app was started with, first in the list.
    base: link::Core,
    _subscriptions: Vec<Subscription>,
}

/// What the cores said when they were started, off the main thread.
struct Started {
    id: String,
    label: Result<Option<String>, String>,
}

impl Workspaces {
    pub fn new(link: crate::Link, target: Target, saved: &Saved, window: &mut Window, cx: &mut Context<Self>) -> Workspaces {
        let base = link.0.address().clone();
        let spaces = parse(saved.get(&key(&base.id())), &base.id());
        let wanted = match target {
            Target::Existing(_) => None,
            Target::New => saved.get(&active_key(&base.id())).map(str::to_string),
        };
        let mut this = Workspaces { views: spaces.iter().map(|_| None).collect(), spaces, active: 0, base, _subscriptions: Vec::new() };
        let first = this.make(link, target, window, cx);
        this.views[0] = Some(first);
        this.show(window, cx);
        this.start_all(wanted, window, cx);
        this
    }

    fn core(&self, i: usize) -> io::Result<link::Core> {
        if i == 0 { Ok(self.base.clone()) } else { link::Core::named(&self.spaces[i].id) }
    }

    /// Every core in the list runs while the app does, so their Claude-s are opened again and
    /// the commands find them. Those named outside the app come along too.
    fn start_all(&mut self, wanted: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let cores: Vec<(link::Core, Option<String>)> = (0..self.spaces.len()).filter_map(|i| Some((self.core(i).ok()?, self.spaces[i].label.clone()))).collect();
        let several = self.spaces.len() > 1;
        let discover = self.base.id() == "default";
        let started = cx.background_executor().spawn(async move {
            let mut started: Vec<Started> = cores.iter().enumerate().map(|(i, (core, label))| start(core, label.as_deref(), i == 0 && several)).collect();
            if discover {
                for listed in cores::list(false).unwrap_or_default() {
                    if listed.name.is_some()
                        && !started.iter().any(|s| s.id == listed.id)
                        && let Ok(core) = link::Core::named(&listed.id)
                    {
                        started.push(start(&core, None, false));
                    }
                }
            }
            started
        });
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| this.started(started, wanted, window, cx));
        })
        .detach();
    }

    fn started(&mut self, started: Vec<Started>, wanted: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        for s in started {
            let i = match self.spaces.iter().position(|x| x.id == s.id) {
                Some(i) => i,
                None => {
                    self.spaces.push(Space { id: s.id.clone(), label: None });
                    self.views.push(None);
                    self.spaces.len() - 1
                }
            };
            match s.label {
                Ok(label) => {
                    if label.is_some() {
                        self.spaces[i].label = label;
                    }
                    self.open(i, window, cx);
                }
                Err(e) => eprintln!("nerdr-app: could not start the core {}: {e}", s.id),
            }
        }
        self.save();
        let wanted = wanted.and_then(|w| self.spaces.iter().position(|s| s.id == w).or_else(|| w.parse().ok()));
        match wanted {
            Some(i) if self.active == 0 && i != 0 => self.go(i, window, cx),
            _ => self.show(window, cx),
        }
    }

    fn make(&mut self, link: crate::Link, target: Target, window: &mut Window, cx: &mut Context<Self>) -> Entity<TerminalView> {
        let view = crate::build_view(link, target, &Saved::load(), window, cx);
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &Event, window, cx| this.on_event(event, window, cx));
        self._subscriptions.push(subscription);
        view
    }

    /// The core is started if it is not running.
    fn open(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.views[i].is_some() {
            return true;
        }
        match self.core(i).and_then(|c| core::connect(&c)) {
            Ok(link) => {
                let view = self.make(link, Target::New, window, cx);
                self.views[i] = Some(view);
                true
            }
            Err(e) => {
                let message = format!("Fikk ikke koblet til {}: {e}", self.spaces[i].shown(i == 0));
                eprintln!("nerdr-app: {message}");
                if let Some(view) = self.current() {
                    view.update(cx, |v, cx| {
                        v.workspaces.error = Some(message);
                        cx.notify();
                    });
                }
                false
            }
        }
    }

    fn current(&self) -> Option<&Entity<TerminalView>> {
        self.views[self.active].as_ref()
    }

    fn on_event(&mut self, event: &Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Go(i) => self.go(*i, window, cx),
            Event::Name(Some(i), label) if *i < self.spaces.len() && !label.is_empty() => {
                self.spaces[*i].label = Some(label.clone());
                if let Ok(core) = self.core(*i) {
                    let label = label.clone();
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(e) = cores::rename(&core, &label) {
                                eprintln!("nerdr-app: could not name the core {}: {e}", core.id());
                            }
                        })
                        .detach();
                }
                self.show(window, cx);
            }
            Event::Name(None, label) => self.add(label.clone(), window, cx),
            Event::Name(..) => {}
            Event::Close(i) if *i > 0 && *i < self.spaces.len() => {
                let i = *i;
                if let Ok(closed) = self.core(i) {
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(e) = cores::remove(&closed) {
                                eprintln!("nerdr-app: could not remove the core {}: {e}", closed.id());
                            }
                        })
                        .detach();
                }
                self.spaces.remove(i);
                self.views.remove(i);
                self.save();
                if self.active >= i {
                    self.active -= 1;
                }
                settings::save_value(&active_key(&self.base.id()), &self.spaces[self.active].id);
                if !self.open(self.active, window, cx) {
                    self.active = 0;
                }
                self.show(window, cx);
            }
            Event::Close(_) => {}
            Event::AskClose(i) if *i > 0 => {
                let i = *i;
                self.go(i, window, cx);
                if self.active == i
                    && let Some(view) = self.current()
                {
                    view.update(cx, |v, cx| {
                        v.workspaces.closing = true;
                        v.workspaces.menu = true;
                        cx.notify();
                    });
                }
            }
            Event::AskClose(_) => {}
        }
    }

    /// The new core is started and named off the main thread, and the first one gets a name
    /// too, since there are now names to tell them apart by.
    fn add(&mut self, label: String, window: &mut Window, cx: &mut Context<Self>) {
        if label.is_empty() {
            return;
        }
        let first = (self.spaces.len() == 1).then(|| (self.base.clone(), self.spaces[0].shown(true)));
        let made = cx.background_executor().spawn(async move {
            let first = first.and_then(|(core, label)| start(&core, Some(&label), true).label.ok().flatten());
            let id = cores::new_id(&cores::list(true).unwrap_or_default());
            let core = link::Core::named(&id).map_err(|e| e.to_string())?;
            cores::rename(&core, &label).map_err(|e| e.to_string())?;
            Ok::<_, String>((id, label, first))
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| match made {
                Ok((id, label, first)) => {
                    if first.is_some() {
                        this.spaces[0].label = first;
                    }
                    this.spaces.push(Space { id, label: Some(label) });
                    this.views.push(None);
                    this.save();
                    this.go(this.spaces.len() - 1, window, cx);
                }
                Err(e) => {
                    eprintln!("nerdr-app: could not make a space: {e}");
                    if let Some(view) = this.current() {
                        view.update(cx, |v, cx| {
                            v.workspaces.error = Some(format!("Fikk ikke laget området: {e}"));
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn go(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i == self.active || i >= self.spaces.len() || !self.open(i, window, cx) {
            return;
        }
        let mut list = None;
        if let Some(old) = self.current() {
            old.update(cx, |v, cx| {
                list = Some((v.list_width, v.list_hidden));
                v.set_shown(false, window, cx);
            });
        }
        self.active = i;
        if let (Some((width, hidden)), Some(new)) = (list, self.current()) {
            new.update(cx, |v, _| {
                v.list_width = width;
                v.list_hidden = hidden;
            });
        }
        settings::save_value(&active_key(&self.base.id()), &self.spaces[i].id);
        self.show(window, cx);
    }

    fn save(&self) {
        settings::save_value(&key(&self.base.id()), &write(&self.spaces));
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let labels: Vec<String> = self.spaces.iter().enumerate().map(|(i, s)| s.shown(i == 0)).collect();
        let active = self.active;
        for (i, view) in self.views.iter().enumerate() {
            if let Some(view) = view {
                view.update(cx, |v, cx| {
                    v.workspaces.labels = labels.clone();
                    v.workspaces.active = active;
                    v.workspaces.error = None;
                    if i == active {
                        v.set_shown(true, window, cx);
                    }
                    cx.notify();
                });
            }
        }
        if let Some(view) = self.current() {
            window.focus(&view.focus_handle(cx), cx);
        }
        cx.notify();
    }
}

/// `label` is given to a core that has no name, which is how the names from before the core
/// kept them move over.
fn start(core: &link::Core, label: Option<&str>, first: bool) -> Started {
    let id = core.id();
    let info = match cores::info(core, true) {
        Ok(Some(info)) => info,
        Ok(None) => return Started { id, label: Err("did not start".into()) },
        // A core from before the names has no `core.get`, and is still a space.
        Err(e) => {
            eprintln!("nerdr-app: the core {id} did not say its name: {e}");
            return Started { id, label: Ok(label.map(String::from)) };
        }
    };
    let label = match (info.name, label.or(first.then_some("main"))) {
        (Some(name), _) => Some(name),
        (None, Some(label)) => cores::rename(core, label).ok().and_then(|i| i.name),
        (None, None) => None,
    };
    Started { id, label: Ok(label) }
}

impl Focusable for Workspaces {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.current().map(|v| v.focus_handle(cx)).expect("the active space has a view")
    }
}

impl Render for Workspaces {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.current().cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn space(id: &str, label: Option<&str>) -> Space {
        Space { id: id.into(), label: label.map(String::from) }
    }

    #[test]
    fn the_core_the_app_starts_with_is_always_first() {
        assert_eq!(parse(None, "default"), [space("default", None)]);
        assert_eq!(parse(Some("k1a2b,default,k1a2b,../x"), "default"), [space("default", None), space("k1a2b", None)]);
        let spaces = [space("default", None), space("k1a2b", None)];
        assert_eq!(parse(Some(&write(&spaces)), "default"), spaces);
    }

    #[test]
    fn the_names_from_before_go_to_the_cores_they_had() {
        assert_eq!(parse(Some("fagdag:fagdag,jobb:"), "default"), [space("default", Some("jobb")), space("fagdag", Some("fagdag"))]);
        assert_eq!(parse(Some("jobb:,x:x"), "gui"), [space("gui", Some("jobb")), space("gui-x", Some("x"))]);
        assert_eq!(parse(Some("jobb:,k1a2b"), "default"), [space("default", Some("jobb")), space("k1a2b", None)]);
    }

    #[test]
    fn a_test_core_keeps_its_spaces_apart_from_the_users() {
        assert_eq!(key("default"), "spaces");
        assert_eq!(key("gui"), "spaces-gui");
        assert_eq!((active_key("default"), active_key("gui")), ("space".to_string(), "space-gui".to_string()));
    }

    #[test]
    fn a_long_name_stops_where_the_field_has_room() {
        let mut n = Naming { text: String::new(), space: None };
        for c in "fagdag med lang tekst".chars() {
            let key = Keystroke { key: c.to_string(), key_char: Some(c.to_string()), ..Default::default() };
            n.key(&key);
        }
        assert_eq!(n.text, "fagdag med lang ");
        assert_eq!(clean_label(&n.text), "fagdag med lang");
    }

    #[test]
    fn a_space_without_a_name_shows_its_id() {
        assert_eq!(space("default", None).shown(true), "main");
        assert_eq!(space("k1a2b", None).shown(false), "k1a2b");
        assert_eq!(space("k1a2b", Some("fagdag")).shown(false), "fagdag");
    }
}
