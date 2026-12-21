use crate::display::DisplaySetParams;
use crate::events::{
    ClipboardEvent, CwdEvent, ExitedEvent, ForegroundEvent, LabelsEvent, SizeEvent, StatusEvent,
    TitleEvent,
};
use crate::identity::{CoreInfo, CoreRenameParams};
use crate::input::InputParams;
use crate::restore::{TakeResult, UpgradeParams};
use crate::screen::{ScreenParams, ScrollbackParams, ScrollbackResult};
use crate::session::{RenameParams, Session, SessionListResult};
use crate::terminal::{
    AttachParams, IdParams, LabelParams, ListResult, ReadParams, ReadResult, ResizeParams,
    StartParams, Terminal, WaitParams,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

pub trait Method {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned;
    type Result: Serialize + DeserializeOwned;
}

/// One line per method: the marker type, the `Method` impl, `METHODS` and the
/// schema entry all come from it, so none of them can be forgotten.
macro_rules! methods {
    ($($(#[doc = $doc:literal])+ $ty:ident $name:literal : $params:ty => $result:ty;)*) => {
        $(
            pub enum $ty {}
            impl Method for $ty {
                const NAME: &'static str = $name;
                type Params = $params;
                type Result = $result;
            }
        )*

        pub const METHODS: &[&str] = &[$($name),*];

        /// Name, description, params schema and result schema of every method.
        #[cfg(test)]
        pub(crate) fn describe(g: &mut schemars::SchemaGenerator) -> Vec<serde_json::Value> {
            vec![$(serde_json::json!({
                "name": $name,
                "description": concat!($($doc),+).trim(),
                "params": g.subschema_for::<$params>(),
                "result": g.subschema_for::<$result>(),
            })),*]
        }
    };
}

methods! {
    /// Handshake. The first call on a connection.
    Hello "hello": HelloParams => HelloResult;
    /// The OpenRPC document describing this API.
    Discover "rpc.discover": Empty => serde_json::Value;
    /// Start a program in a new terminal, in a new session or one that exists.
    TerminalStart "terminal.start": StartParams => Terminal;
    /// All terminals, running and exited, and their sessions.
    TerminalList "terminal.list": Empty => ListResult;
    /// One terminal.
    TerminalGet "terminal.get": IdParams => Terminal;
    /// End the program and remove the terminal. Replies when the process is gone.
    TerminalStop "terminal.stop": IdParams => Terminal;
    /// Screen and history as plain text.
    TerminalRead "terminal.read": ReadParams => ReadResult;
    /// Colors and cell size the core answers the programs' questions with. The latest call applies to every terminal.
    DisplaySet "display.set": DisplaySetParams => Empty;
    /// Set a terminal's size. The program gets SIGWINCH.
    TerminalResize "terminal.resize": ResizeParams => Terminal;
    /// Keys, text, paste, mouse and focus, encoded for the modes the program asked for.
    TerminalInput "terminal.input": InputParams => Empty;
    /// History rows above the screen, in the screen's row format. Numbers stay with their row; a resize gives the history new ones.
    TerminalScrollback "terminal.scrollback": ScrollbackParams => ScrollbackResult;
    /// Start watching a terminal with a role. Attaching again changes the role.
    TerminalAttach "terminal.attach": AttachParams => Terminal;
    /// Stop watching a terminal. Not an error when the connection was not attached.
    TerminalDetach "terminal.detach": IdParams => Empty;
    /// Set and remove labels. Replies with the terminal.
    TerminalLabel "terminal.label": LabelParams => Terminal;
    /// Wait until the terminal's status is one of `status`. Replies with the terminal at once if it already is, and with `exited` if the program ends first or `timeout` when the time runs out.
    TerminalWait "terminal.wait": WaitParams => Terminal;
    /// Get the `events.*` notifications for every terminal and session from now on. Replies with the terminals and sessions as they are, so none falls between a list and the subscription. Subscribing again is not an error.
    EventsSubscribe "events.subscribe": Empty => ListResult;
    /// All sessions.
    SessionList "session.list": Empty => SessionListResult;
    /// Give a session a new name. Replies with the session.
    SessionRename "session.rename": RenameParams => Session;
    /// What the previous core of this session ran when it stopped, once: the first call gets it, and later calls get none, nor do calls after a terminal has started in this core. Start a terminal with `replay` to give it the screen and history one of them had.
    RestoreTake "restore.take": Empty => TakeResult;
    /// The core itself: its id and the name people see.
    CoreGet "core.get": Empty => CoreInfo;
    /// Give the core a name people see. The id stays, since terminals have the socket it names. Replies with the core.
    CoreRename "core.rename": CoreRenameParams => CoreInfo;
    /// Replace this core with the one at `binary`, in the same process, so every program keeps running with its screen. Replies only with an error, and then this core goes on as before. Otherwise the connection closes, and the new core is behind the same socket.
    CoreUpgrade "core.upgrade": UpgradeParams => Empty;
}

/// Messages the core sends without being asked. Like `methods!`, one line each.
macro_rules! notifications {
    ($($(#[doc = $doc:literal])+ $ty:ident $name:literal : $params:ty;)*) => {
        $(
            pub enum $ty {}
            impl NotificationType for $ty {
                const NAME: &'static str = $name;
                type Params = $params;
            }
        )*

        pub const NOTIFICATIONS: &[&str] = &[$($name),*];

        #[cfg(test)]
        pub(crate) fn describe_notifications(g: &mut schemars::SchemaGenerator) -> Vec<serde_json::Value> {
            vec![$(serde_json::json!({
                "name": $name,
                "description": concat!($($doc),+).trim(),
                "params": g.subschema_for::<$params>(),
            })),*]
        }
    };
}

pub trait NotificationType {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned;
}

notifications! {
    /// The screen of an attached terminal: all of it, or the rows that changed since the last one.
    TerminalScreen "terminal.screen": ScreenParams;
    /// A session was made or got a new name. Comes before the `started` of its first terminal.
    EventSession "events.session": Session;
    /// The last terminal of a session was removed, and the session with it. Follows that terminal's `removed`.
    EventSessionRemoved "events.session_removed": IdParams;
    /// A terminal was started. The whole terminal; the other events carry only what changed.
    EventStarted "events.started": Terminal;
    /// The program ended. The terminal stays until it is stopped.
    EventExited "events.exited": ExitedEvent;
    /// The terminal was stopped and is gone. Follows `exited`.
    EventRemoved "events.removed": IdParams;
    /// The program set a new title.
    EventTitle "events.title": TitleEvent;
    /// The terminal's current directory changed.
    EventCwd "events.cwd": CwdEvent;
    /// The process that owns the terminal's input changed, for example a shell starting a program.
    EventForeground "events.foreground": ForegroundEvent;
    /// The program rang the bell.
    EventBell "events.bell": IdParams;
    /// The program asked to put text on the clipboard, with OSC 52. The core keeps no
    /// clipboard, so a client that wants the copy writes it to its own.
    EventClipboard "events.clipboard": ClipboardEvent;
    /// The program reported a new status, or cleared it.
    EventStatus "events.status": StatusEvent;
    /// The labels changed. Has all labels after the change.
    EventLabels "events.labels": LabelsEvent;
    /// The size changed, by a resize or because another viewer took the lead.
    EventSize "events.size": SizeEvent;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Empty {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct HelloParams {
    /// Protocol version the client speaks.
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct HelloResult {
    /// Protocol version the core speaks.
    pub version: u32,
    /// Version of the nerdr-core binary.
    pub core_version: String,
}
