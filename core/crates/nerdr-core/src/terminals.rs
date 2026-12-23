use crate::env;
use crate::events::Subscribers;
use crate::hub::{ConnId, HubMsg, Outgoing, Responder};
use crate::outlet::Outlet;
use crate::restore::{Item, Saver};
use crate::screen::Frame;
use crate::sessions::Sessions;
use crate::terminal::display::Display;
use crate::terminal::pty::{self, Spec};
use crate::terminal::vt::now_ms;
use crate::terminal::{self, Command, Event, Handle, InputError};
use crate::viewers::{takes_the_lead, Change, Viewers};
use crate::waits::{holds, Waits};
use ghostty_sys::GhosttyColorRgb;
use nerdr_core_protocol::display::{DisplaySetParams, Rgb};
use nerdr_core_protocol::events::{
    ClipboardEvent, CwdEvent, ExitedEvent, ForegroundEvent, LabelsEvent, SizeEvent, StatusEvent,
    TitleEvent,
};
use nerdr_core_protocol::input::InputParams;
use nerdr_core_protocol::methods::{
    Empty, EventBell, EventClipboard, EventCwd, EventExited, EventForeground, EventLabels,
    EventRemoved, EventSession, EventSessionRemoved, EventSize, EventStarted, EventStatus,
    EventTitle,
};
use nerdr_core_protocol::restore::Previous;
use nerdr_core_protocol::screen::{ScrollbackParams, MAX_SCROLLBACK_ROWS};
use nerdr_core_protocol::session::{RenameParams, Session, SessionListResult};
use nerdr_core_protocol::terminal::{
    AttachParams, Exit, IdParams, LabelParams, ListResult, ReadParams, ReadResult, ResizeParams,
    StartParams, State, Status, Terminal, WaitParams,
};
use nerdr_core_protocol::{ErrorKind, RpcError};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod hand_over;

const DEFAULT_SIZE: (u16, u16) = (80, 24);

/// Far above any screen. Without a limit libghostty would allocate for 65535 x 65535 cells.
const MAX_SIZE: u16 = 1000;
const MAX_PALETTE_ENTRIES: usize = 256;

struct Entry {
    info: Terminal,
    handle: Handle,
    stopping: Vec<Responder>,
    viewers: Viewers,
    outlets: HashMap<ConnId, Outlet>,
    /// The newest frame, for a viewer that attaches while the terminal is quiet.
    latest: Option<Arc<Frame>>,
    display: Arc<Display>,
    /// `terminal.input` calls sent to the terminal thread. The thread counts the same way,
    /// so a status tagged with this number came after the latest input.
    inputs: u64,
    status_after_inputs: u64,
    ended: Option<Instant>,
}

pub struct Terminals {
    entries: BTreeMap<u64, Entry>,
    sessions: Sessions,
    next_id: u64,
    last_size: (u16, u16),
    /// The latest `display.set` from any connection, for terminals nobody leads.
    display: Arc<Display>,
    displays: HashMap<ConnId, Arc<Display>>,
    shutting_down: bool,
    subscribers: Subscribers,
    waits: Waits<Responder>,
    socket: PathBuf,
    hub: Sender<HubMsg>,
    saver: Saver,
}

impl Terminals {
    /// The core removes `NERDR_CORE_SOCKET` from its own environment, so the
    /// path comes from the caller.
    pub fn new(socket: PathBuf, hub: Sender<HubMsg>, saver: Saver) -> Terminals {
        Terminals {
            entries: BTreeMap::new(),
            sessions: Sessions::default(),
            next_id: 0,
            last_size: DEFAULT_SIZE,
            display: Arc::new(Display::default()),
            displays: HashMap::new(),
            shutting_down: false,
            subscribers: Subscribers::default(),
            waits: Waits::default(),
            socket,
            hub,
            saver,
        }
    }

    pub fn start(&mut self, params: StartParams) -> Result<Terminal, RpcError> {
        if self.shutting_down {
            return Err(invalid("the core is shutting down".to_string()));
        }
        validate_start(&params)?;
        let (cols, rows) = start_size(params.cols, params.rows, self.last_size)?;
        if !Path::new(&params.cwd).is_dir() {
            return Err(invalid(format!("cwd {:?} is not a directory", params.cwd)));
        }
        let place = self.sessions.place(
            params.session.as_deref(),
            params.session_name.as_deref(),
            &params.cwd,
        )?;
        let base_env = params
            .env
            .map(env::from_client)
            .transpose()
            .map_err(invalid)?;
        let number = self.next_id + 1;
        let id = format!("t{number}");
        let env = [
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("COLORTERM".to_string(), "truecolor".to_string()),
            ("NERDR_CORE_TERMINAL".to_string(), id.clone()),
            (
                "NERDR_CORE_SOCKET".to_string(),
                self.socket.to_string_lossy().into_owned(),
            ),
        ];
        let spawned = pty::spawn(&Spec {
            argv: &params.command,
            cwd: Path::new(&params.cwd),
            cols,
            rows,
            base_env: base_env.as_deref(),
            env: &env,
            cell_px: self.display.cell_px,
        })
        .map_err(|e| invalid(format!("cannot start {}: {e}", params.command[0])))?;

        self.next_id = number;
        self.last_size = (cols, rows);
        let (session, created) = self.sessions.add(place, number);
        let info = Terminal {
            id: id.clone(),
            session,
            command: params.command,
            cwd: params.cwd.clone(),
            start_cwd: params.cwd,
            pid: spawned.pid as u32,
            cols,
            rows,
            labels: params.labels,
            started: now_ms(),
            exit: None,
            title: String::new(),
            foreground: None,
            status: None,
        };
        let replay = params
            .replay
            .and_then(|old| self.saver.previous_screen(&old));
        let hub = self.hub.clone();
        let handle = terminal::start(
            &id,
            spawned,
            cols,
            rows,
            &self.display,
            replay,
            move |event| {
                let _ = hub.send(HubMsg::Terminal { id: number, event });
            },
        );
        self.entries.insert(
            number,
            Entry {
                info: info.clone(),
                handle,
                stopping: Vec::new(),
                viewers: Viewers::default(),
                outlets: HashMap::new(),
                latest: None,
                display: self.display.clone(),
                inputs: 0,
                status_after_inputs: 0,
                ended: None,
            },
        );
        self.saver.changed();
        // From now on the list is older than what this core runs.
        self.saver.take();
        if let Some(created) = created {
            self.subscribers.emit::<EventSession>(&created);
        }
        self.subscribers.emit::<EventStarted>(&info);
        Ok(info)
    }

    pub fn sessions(&self) -> SessionListResult {
        SessionListResult {
            sessions: self.sessions.list(),
        }
    }

    /// A terminal id renames its session, so an agent can name its own session
    /// from `NERDR_CORE_TERMINAL` without looking the session up first.
    pub fn rename_session(&mut self, params: RenameParams) -> Result<Session, RpcError> {
        let id = if params.id.starts_with('t') {
            self.entry(&params.id)?.1.info.session.clone()
        } else {
            params.id
        };
        let (session, changed) = self.sessions.rename(&id, &params.name)?;
        if changed {
            self.saver.changed();
            self.subscribers.emit::<EventSession>(&session);
        }
        Ok(session)
    }

    pub fn subscribe(&mut self, conn: ConnId, out: Sender<Outgoing>) -> ListResult {
        self.subscribers.add(conn, out);
        self.list()
    }

    pub fn label(&mut self, params: LabelParams) -> Result<Terminal, RpcError> {
        let (_, entry) = entry_mut(&mut self.entries, &params.id)?;
        let changed = apply_labels(&mut entry.info.labels, params.set, &params.remove)?;
        if changed {
            self.saver.changed();
            self.subscribers.emit::<EventLabels>(&LabelsEvent {
                id: params.id,
                labels: entry.info.labels.clone(),
            });
        }
        Ok(entry.info.clone())
    }

    /// Applies to the terminals the connection leads and to those nobody leads.
    pub fn set_display(&mut self, conn: ConnId, params: DisplaySetParams) -> Result<(), RpcError> {
        if params.colors.palette.len() > MAX_PALETTE_ENTRIES {
            return Err(invalid(format!(
                "palette has {} entries; the most is {MAX_PALETTE_ENTRIES}",
                params.colors.palette.len()
            )));
        }
        let color = |c: Rgb| GhosttyColorRgb {
            r: c.r,
            g: c.g,
            b: c.b,
        };
        let display = Arc::new(Display {
            foreground: params.colors.foreground.map(color),
            background: params.colors.background.map(color),
            cursor: params.colors.cursor.map(color),
            palette: params.colors.palette.into_iter().map(color).collect(),
            cell_px: params.cell_px.map_or((0, 0), |c| (c.width, c.height)),
        });
        self.display = display.clone();
        self.displays.insert(conn, display.clone());
        for entry in self.entries.values_mut() {
            if entry.viewers.leader().is_none_or(|l| l == conn) {
                entry.display = display.clone();
                entry.handle.send(Command::Display(display.clone()));
            }
        }
        Ok(())
    }

    /// Does not wait for the terminal thread: the PTY is open and an exited terminal is refused here.
    pub fn resize(&mut self, conn: ConnId, params: ResizeParams) -> Result<Terminal, RpcError> {
        check_size(params.cols, params.rows)?;
        let (number, entry) = entry_mut(&mut self.entries, &params.id)?;
        if entry.info.exit.is_some() {
            return Err(exited(&entry.info, format!("{} has exited", params.id)));
        }
        let size = (params.cols, params.rows);
        let mut change = entry.viewers.resize(conn, size).map_err(|_| {
            RpcError::new(
                ErrorKind::NotControl,
                format!("this connection does not control {}", params.id),
            )
            .hint("terminal.attach with role control first")
        })?;
        if entry.viewers.leader() == Some(conn) {
            change.size = Some(size);
        }
        self.apply(number, change);
        Ok(self.entries[&number].info.clone())
    }

    pub fn attach(&mut self, conn: ConnId, outlet: Outlet, params: AttachParams, reply: Responder) {
        let (number, entry) = match entry_mut(&mut self.entries, &params.id) {
            Ok(found) => found,
            Err(e) => return reply.fail(e),
        };
        let was_empty = entry.viewers.is_empty();
        let change = entry.viewers.attach(conn, params.role);
        entry.outlets.insert(conn, outlet.clone());
        if was_empty {
            entry.handle.send(Command::Watch(true));
        }
        let latest = entry.latest.clone();
        self.apply(number, change);
        // The reply is queued before the screen, and the writer sends them in that order.
        reply.send(Ok(self.entries[&number].info.clone()));
        if let Some(frame) = latest {
            outlet.put(number, frame, true);
        }
    }

    pub fn detach(&mut self, conn: ConnId, params: IdParams) -> Result<(), RpcError> {
        let number = self.entry(&params.id)?.0;
        self.remove_viewer(number, conn);
        Ok(())
    }

    pub fn disconnect(&mut self, conn: ConnId) {
        self.displays.remove(&conn);
        self.subscribers.remove(conn);
        self.waits.forget(conn);
        let attached: Vec<u64> = self
            .entries
            .iter()
            .filter(|(_, e)| e.outlets.contains_key(&conn))
            .map(|(n, _)| *n)
            .collect();
        for number in attached {
            self.remove_viewer(number, conn);
        }
    }

    fn remove_viewer(&mut self, number: u64, conn: ConnId) {
        let Some(entry) = self.entries.get_mut(&number) else {
            return;
        };
        let Some(outlet) = entry.outlets.remove(&conn) else {
            return;
        };
        outlet.forget(number);
        let change = entry.viewers.detach(conn);
        if entry.viewers.is_empty() {
            entry.handle.send(Command::Watch(false));
            entry.latest = None;
        }
        self.apply(number, change);
    }

    /// With no leader left the terminal keeps the size and the display it has.
    fn apply(&mut self, number: u64, change: Change) {
        let Some(entry) = self.entries.get_mut(&number) else {
            return;
        };
        if let Some((cols, rows)) = change.size {
            if entry.info.exit.is_none() {
                let moved = (entry.info.cols, entry.info.rows) != (cols, rows);
                entry.info.cols = cols;
                entry.info.rows = rows;
                entry.handle.send(Command::Resize { cols, rows });
                self.last_size = (cols, rows);
                if moved {
                    self.subscribers.emit::<EventSize>(&SizeEvent {
                        id: entry.info.id.clone(),
                        cols,
                        rows,
                    });
                }
            }
        }
        if change.leader_changed {
            let display = entry.viewers.leader().and_then(|l| self.displays.get(&l));
            if let Some(display) = display.filter(|d| !Arc::ptr_eq(d, &entry.display)) {
                entry.display = display.clone();
                entry.handle.send(Command::Display(display.clone()));
            }
        }
    }

    /// The list is written before anything stops, and not after, so it has what ran.
    pub fn shut_down(&mut self) {
        self.save(Instant::now());
        self.shutting_down = true;
        for entry in self.entries.values() {
            if let Some(path) = self.saver.screen_path(&entry.info.id) {
                entry.handle.send(Command::Save(path));
            }
            entry.handle.send(Command::Stop);
        }
    }

    pub fn take_previous(&mut self) -> Option<Previous> {
        self.saver.take()
    }

    pub fn save(&mut self, now: Instant) {
        if !self.shutting_down && self.saver.due(now) {
            let sessions = self.sessions.list();
            let items = self.entries.values().filter_map(|e| item(e, &sessions));
            self.saver.save(items.collect(), now);
        }
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn list(&self) -> ListResult {
        ListResult {
            terminals: self.entries.values().map(|e| e.info.clone()).collect(),
            sessions: self.sessions.list(),
        }
    }

    pub fn get(&self, params: IdParams) -> Result<Terminal, RpcError> {
        Ok(self.entry(&params.id)?.1.info.clone())
    }

    pub fn read(&self, params: ReadParams, reply: Responder) {
        match self.entry(&params.id) {
            Ok((_, entry)) => entry.handle.send(Command::Read {
                lines: params.lines,
                reply: Box::new(move |text| reply.send(Ok(ReadResult { text }))),
            }),
            Err(e) => reply.fail(e),
        }
    }

    pub fn scrollback(&self, params: ScrollbackParams, reply: Responder) {
        if params.count > MAX_SCROLLBACK_ROWS {
            return reply.fail(
                invalid(format!(
                    "count {} is above {MAX_SCROLLBACK_ROWS}",
                    params.count
                ))
                .hint(format!(
                    "ask for at most {MAX_SCROLLBACK_ROWS} rows per call"
                )),
            );
        }
        match self.entry(&params.id) {
            Ok((_, entry)) => entry.handle.send(Command::Scrollback {
                from: params.from,
                count: params.count,
                reply: Box::new(move |result| reply.send(Ok(result))),
            }),
            Err(e) => reply.fail(e),
        }
    }

    pub fn input(&mut self, conn: ConnId, params: InputParams, reply: Responder) {
        let (number, entry) = match entry_mut(&mut self.entries, &params.id) {
            Ok(found) => found,
            Err(e) => return reply.fail(e),
        };
        if entry.info.exit.is_some() {
            return reply.fail(exited(&entry.info, format!("{} has exited", params.id)));
        }
        let change = params
            .events
            .iter()
            .any(takes_the_lead)
            .then(|| entry.viewers.activity(conn));
        if let Some(change) = change {
            self.apply(number, change);
        }
        let entry = self.entries.get_mut(&number).expect("just found");
        entry.inputs += 1;
        entry.handle.send(Command::Input {
            events: params.events,
            reply: Box::new(move |result| reply.send(result.map(|()| Empty {}).map_err(rpc_error))),
        });
    }

    pub fn wait(&mut self, conn: ConnId, params: WaitParams, reply: Responder, now: Instant) {
        if params.status.is_empty() || params.status.contains(&State::Other) {
            return reply.fail(invalid(
                "status needs at least one of idle, working, done, blocked, error".into(),
            ));
        }
        let (number, entry) = match self.entry(&params.id) {
            Ok(found) => found,
            Err(e) => return reply.fail(e),
        };
        let after_input = entry.status_after_inputs == entry.inputs;
        if holds(&params.status, entry.info.status.as_ref()) && (after_input || !params.since_input)
        {
            return reply.send(Ok(entry.info.clone()));
        }
        if entry.info.exit.is_some() {
            return reply.fail(exited_before(&entry.info, &params.status));
        }
        let deadline = params.timeout_ms.map(|ms| now + Duration::from_millis(ms));
        self.waits.add(
            number,
            conn,
            params.status,
            params.since_input,
            deadline,
            reply,
        );
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let resave = self.saver.next_deadline();
        self.waits.next_deadline().into_iter().chain(resave).min()
    }

    pub fn expire(&mut self, now: Instant) {
        for (number, since_input, reply) in self.waits.expired(now) {
            let current = self
                .entries
                .get(&number)
                .and_then(|e| e.info.status.as_ref())
                .map_or("none", |s| s.state.as_str());
            reply.fail(
                RpcError::new(
                    ErrorKind::Timeout,
                    format!("the status did not get there in time; it is {current}"),
                )
                .hint(timeout_hint(since_input)),
            );
        }
    }

    pub fn stop(&mut self, params: IdParams, reply: Responder) {
        let entry = match entry_mut(&mut self.entries, &params.id) {
            Ok((_, entry)) => entry,
            Err(e) => return reply.fail(e),
        };
        entry.stopping.push(reply);
        entry.handle.send(Command::Stop);
    }

    pub fn event(&mut self, number: u64, event: Event) {
        if let Event::Gone = event {
            let Some(entry) = self.entries.remove(&number) else {
                return;
            };
            if let Some(item) = item(&entry, &self.sessions.list()) {
                self.saver.departed(item, Instant::now());
            }
            for reply in self.waits.take_terminal(number) {
                reply.fail(exited_before(&entry.info, &[]));
            }
            for outlet in entry.outlets.values() {
                outlet.forget(number);
            }
            self.subscribers.emit::<EventRemoved>(&IdParams {
                id: entry.info.id.clone(),
            });
            if let Some(id) = self.sessions.remove(number) {
                self.subscribers
                    .emit::<EventSessionRemoved>(&IdParams { id });
            }
            for reply in entry.stopping {
                reply.send(Ok(entry.info.clone()));
            }
            return;
        }
        let Some(entry) = self.entries.get_mut(&number) else {
            return;
        };
        match event {
            Event::Gone => {}
            Event::Exited(exit) => {
                // A program that has ended is not working, waiting for input or idle.
                if entry.info.status.as_ref().is_some_and(|s| {
                    matches!(s.state, State::Working | State::Blocked | State::Idle)
                }) {
                    entry.info.status = None;
                    self.subscribers.emit::<EventStatus>(&StatusEvent {
                        id: entry.info.id.clone(),
                        status: None,
                    });
                }
                entry.info.exit = Some(exit.clone());
                entry.ended = Some(Instant::now());
                self.saver.changed();
                // Clients stop a terminal once it ended, so the screen is saved before they hear.
                if let Some(path) = self.saver.screen_path(&entry.info.id) {
                    entry.handle.send(Command::Save(path));
                }
                self.subscribers.emit::<EventExited>(&ExitedEvent {
                    id: entry.info.id.clone(),
                    exit,
                });
                let info = entry.info.clone();
                answer_reached(
                    &mut self.waits,
                    number,
                    &info,
                    entry.status_after_inputs == entry.inputs,
                );
                for reply in self.waits.take_terminal(number) {
                    reply.fail(exited_before(&info, &[]));
                }
            }
            Event::Status {
                status,
                after_inputs,
            } => {
                entry.status_after_inputs = after_inputs;
                let status = match (&entry.info.status, status) {
                    (Some(old), Some(new)) if same_but_time(old, &new) => Some(old.clone()),
                    (_, status) => status,
                };
                if entry.info.status != status {
                    entry.info.status = status.clone();
                    self.subscribers.emit::<EventStatus>(&StatusEvent {
                        id: entry.info.id.clone(),
                        status,
                    });
                }
                let info = entry.info.clone();
                answer_reached(&mut self.waits, number, &info, after_inputs == entry.inputs);
            }
            Event::InputUnwritten => {
                entry.inputs -= 1;
                if entry.status_after_inputs == entry.inputs {
                    let info = entry.info.clone();
                    answer_reached(&mut self.waits, number, &info, true);
                }
            }
            Event::Bell => {
                self.subscribers.emit::<EventBell>(&IdParams {
                    id: entry.info.id.clone(),
                });
            }
            Event::Clipboard(clipboard, text) => {
                self.subscribers.emit::<EventClipboard>(&ClipboardEvent {
                    id: entry.info.id.clone(),
                    clipboard,
                    text,
                });
            }
            Event::Title(title) => {
                if entry.info.title != title {
                    entry.info.title = title.clone();
                    self.subscribers.emit::<EventTitle>(&TitleEvent {
                        id: entry.info.id.clone(),
                        title,
                    });
                }
            }
            Event::Cwd(cwd) => {
                if entry.info.cwd != cwd {
                    entry.info.cwd = cwd.clone();
                    self.saver.changed();
                    self.subscribers.emit::<EventCwd>(&CwdEvent {
                        id: entry.info.id.clone(),
                        cwd,
                    });
                }
            }
            Event::Foreground(process) => {
                if entry.info.foreground.as_ref() != Some(&process) {
                    entry.info.foreground = Some(process.clone());
                    self.subscribers.emit::<EventForeground>(&ForegroundEvent {
                        id: entry.info.id.clone(),
                        foreground: process,
                    });
                }
            }
            Event::Screen(frame) => {
                for outlet in entry.outlets.values() {
                    outlet.put(number, frame.clone(), false);
                }
                if !entry.viewers.is_empty() {
                    entry.latest = Some(frame);
                }
            }
        }
    }

    fn entry(&self, id: &str) -> Result<(u64, &Entry), RpcError> {
        let number = number_of(id)?;
        self.entries
            .get(&number)
            .map(|e| (number, e))
            .ok_or_else(|| not_found(id))
    }
}

fn item(entry: &Entry, sessions: &[Session]) -> Option<Item> {
    let session = sessions.iter().find(|s| s.id == entry.info.session)?;
    Some(Item {
        terminal: entry.info.clone(),
        session: session.clone(),
        ended: entry.ended,
    })
}

fn answer_reached(waits: &mut Waits<Responder>, number: u64, info: &Terminal, after_input: bool) {
    for reply in waits.reached(number, info.status.as_ref(), after_input) {
        reply.send(Ok(info.clone()));
    }
}

/// Borrows only the entries, so the caller can still use the rest of `Terminals`.
fn entry_mut<'a>(
    entries: &'a mut BTreeMap<u64, Entry>,
    id: &str,
) -> Result<(u64, &'a mut Entry), RpcError> {
    let number = number_of(id)?;
    entries
        .get_mut(&number)
        .map(|e| (number, e))
        .ok_or_else(|| not_found(id))
}

fn number_of(id: &str) -> Result<u64, RpcError> {
    id.strip_prefix('t')
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| not_found(id))
}

fn not_found(id: &str) -> RpcError {
    RpcError::new(ErrorKind::NotFound, format!("no terminal {id}"))
        .hint("terminal.list shows the terminals")
}

fn same_but_time(a: &Status, b: &Status) -> bool {
    Status {
        changed: b.changed,
        ..a.clone()
    } == *b
}

fn timeout_hint(since_input: bool) -> String {
    let mut hint = "a program that does not send OSC 7501 never has a status".to_string();
    if !since_input {
        hint.push_str(", and a wait after a send needs since_input");
    }
    hint
}

fn describe_exit(exit: &Exit) -> String {
    match exit {
        Exit {
            signal: Some(s), ..
        } => format!("was killed by signal {s}"),
        Exit { code, .. } => format!("exited {}", code.unwrap_or(0)),
    }
}

fn exited_before(info: &Terminal, wanted: &[State]) -> RpcError {
    let wanted: Vec<String> = wanted.iter().map(|s| s.as_str().to_string()).collect();
    let message = if wanted.is_empty() {
        format!("{} exited while it was waited on", info.id)
    } else {
        format!("{} has exited and is not {}", info.id, wanted.join(" or "))
    };
    exited(info, message)
}

fn exited(info: &Terminal, message: String) -> RpcError {
    let ended = info
        .exit
        .as_ref()
        .map_or("ended".to_string(), describe_exit);
    RpcError::new(ErrorKind::Exited, message).hint(format!("it {ended}; terminal.stop removes it"))
}

fn rpc_error(e: InputError) -> RpcError {
    match e {
        InputError::UnsafePaste => RpcError::new(
            ErrorKind::UnsafePaste,
            "the paste could run commands in the program",
        )
        .hint("ask the user, then send it again with allow_unsafe set"),
        InputError::Invalid(m) => invalid(m),
        InputError::Internal(m) => RpcError::new(ErrorKind::Internal, m),
    }
}

/// Checks everything before changing anything, so a bad call leaves the labels as they were.
fn apply_labels(
    labels: &mut BTreeMap<String, String>,
    set: BTreeMap<String, String>,
    remove: &[String],
) -> Result<bool, RpcError> {
    for key in set.keys().chain(remove) {
        if key.is_empty() || key.contains('=') {
            return Err(invalid(format!("label key {key:?} is empty or has an '='")));
        }
    }
    if let Some(key) = remove.iter().find(|k| set.contains_key(*k)) {
        return Err(invalid(format!("label {key:?} is in both set and remove")));
    }
    let before = labels.clone();
    for key in remove {
        labels.remove(key);
    }
    labels.extend(set);
    Ok(*labels != before)
}

pub(crate) fn invalid(message: String) -> RpcError {
    RpcError::new(ErrorKind::Invalid, message)
}

fn validate_start(params: &StartParams) -> Result<(), RpcError> {
    if params
        .command
        .first()
        .is_none_or(|program| program.is_empty())
    {
        return Err(invalid("command is empty".into()));
    }
    if !Path::new(&params.cwd).is_absolute() {
        return Err(
            invalid(format!("cwd {:?} is not an absolute path", params.cwd))
                .hint("the core runs in /, so a relative cwd means nothing"),
        );
    }
    Ok(())
}

fn check_size(cols: u16, rows: u16) -> Result<(), RpcError> {
    if cols == 0 || rows == 0 || cols > MAX_SIZE || rows > MAX_SIZE {
        return Err(invalid(format!(
            "cols and rows must be from 1 to {MAX_SIZE}, got {cols}x{rows}"
        )));
    }
    Ok(())
}

/// The size the client asked for, else the size the last terminal had.
fn start_size(
    cols: Option<u16>,
    rows: Option<u16>,
    last: (u16, u16),
) -> Result<(u16, u16), RpcError> {
    match (cols, rows) {
        (Some(c), Some(r)) => check_size(c, r).map(|()| (c, r)),
        (None, None) => Ok(last),
        _ => Err(invalid("give both cols and rows, or neither".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(command: &[&str], cwd: &str) -> StartParams {
        StartParams {
            command: command.iter().map(|s| s.to_string()).collect(),
            cwd: cwd.into(),
            ..Default::default()
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn keys(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn the_timeout_hint_asks_for_since_input_only_when_it_was_missing() {
        assert!(timeout_hint(false).contains("needs since_input"));
        assert!(!timeout_hint(true).contains("since_input"));
    }

    #[test]
    fn an_exit_is_described_by_code_or_signal() {
        let exited = Exit {
            code: Some(0),
            signal: None,
        };
        let killed = Exit {
            code: None,
            signal: Some(9),
        };
        assert_eq!(describe_exit(&exited), "exited 0");
        assert_eq!(describe_exit(&killed), "was killed by signal 9");
    }

    #[test]
    fn labels_are_set_and_removed() {
        let mut labels = map(&[("a", "1"), ("b", "2")]);
        assert!(apply_labels(&mut labels, map(&[("c", "3"), ("a", "9")]), &keys(&["b"])).unwrap());
        assert_eq!(labels, map(&[("a", "9"), ("c", "3")]));
    }

    #[test]
    fn labels_that_do_not_change_report_no_change() {
        let mut labels = map(&[("a", "1")]);
        assert!(!apply_labels(&mut labels, map(&[("a", "1")]), &keys(&["missing"])).unwrap());
        assert!(!apply_labels(&mut labels, BTreeMap::new(), &[]).unwrap());
    }

    #[test]
    fn a_bad_label_call_changes_nothing() {
        let mut labels = map(&[("a", "1")]);
        for (set, remove) in [
            (map(&[("", "x")]), keys(&[])),
            (map(&[("k=v", "x")]), keys(&[])),
            (map(&[("ok", "x")]), keys(&["a", ""])),
            (map(&[("a", "2")]), keys(&["a"])),
        ] {
            assert!(apply_labels(&mut labels, set, &remove).is_err());
            assert_eq!(labels, map(&[("a", "1")]));
        }
    }

    #[test]
    fn an_empty_command_is_invalid() {
        assert!(validate_start(&params(&[], "/")).is_err());
        assert!(validate_start(&params(&[""], "/")).is_err());
    }

    #[test]
    fn a_relative_cwd_is_invalid() {
        assert!(validate_start(&params(&["sh"], "work")).is_err());
        assert!(validate_start(&params(&["sh"], "/")).is_ok());
    }

    #[test]
    fn the_size_comes_from_the_client_then_the_last_terminal_then_80_by_24() {
        assert_eq!(
            start_size(Some(100), Some(30), (80, 24)).unwrap(),
            (100, 30)
        );
        assert_eq!(start_size(None, None, (120, 40)).unwrap(), (120, 40));
        assert_eq!(start_size(None, None, DEFAULT_SIZE).unwrap(), (80, 24));
    }

    #[test]
    fn half_a_size_or_a_zero_is_invalid() {
        assert!(start_size(Some(100), None, (80, 24)).is_err());
        assert!(start_size(None, Some(30), (80, 24)).is_err());
        assert!(start_size(Some(0), Some(30), (80, 24)).is_err());
    }

    #[test]
    fn a_size_above_the_limit_is_invalid() {
        assert!(check_size(MAX_SIZE, MAX_SIZE).is_ok());
        assert!(check_size(MAX_SIZE + 1, 24).is_err());
        assert!(check_size(80, MAX_SIZE + 1).is_err());
        assert!(start_size(Some(u16::MAX), Some(u16::MAX), (80, 24)).is_err());
    }
}
