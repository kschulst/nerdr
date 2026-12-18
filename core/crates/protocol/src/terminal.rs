use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How a terminal's program ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Exit {
    /// Set when the program exited by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// Set when a signal killed the program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct StartParams {
    /// The program and its arguments. Looked up in `PATH`.
    pub command: Vec<String>,
    /// Absolute path of an existing directory. Required: the core runs in `/`.
    pub cwd: String,
    /// Both or neither. Without them the terminal gets the size the last terminal was given (at start or by a resize), else 80x24.
    #[serde(default)]
    pub cols: Option<u16>,
    #[serde(default)]
    pub rows: Option<u16>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// Join this session. Without it and `session_name` the terminal gets a new session named after the last part of `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Name for a new session. The core adds `-2`, `-3` and so on when another session has it. Not together with `session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_name: Option<String>,
    /// The environment to start from instead of the core's, such as the one the user has now. The core still removes the variables that describe the terminal the client runs in, and sets its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
    /// The id of a terminal in the list from `restore.take`. The screen and history it had when the previous core stopped are written to the new terminal before anything the program writes. Nothing when the core has none for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct IdParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ReadParams {
    pub id: String,
    /// The last this many lines of history and screen. Without it, the visible screen.
    #[serde(default)]
    pub lines: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ResizeParams {
    pub id: String,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ReadResult {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct ListResult {
    pub terminals: Vec<Terminal>,
    #[serde(default)]
    pub sessions: Vec<Session>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Terminal {
    /// `t1`, `t2` and so on. Never reused within one core.
    pub id: String,
    /// The id of the session the terminal is in. Never changes.
    #[serde(default)]
    pub session: String,
    pub command: Vec<String>,
    /// The directory the program is in now: from OSC 7, else the foreground process's, else where it started.
    pub cwd: String,
    /// The directory the program started in. Never changes.
    #[serde(default)]
    pub start_cwd: String,
    pub pid: u32,
    pub cols: u16,
    pub rows: u16,
    pub labels: BTreeMap<String, String>,
    /// Unix time in milliseconds.
    pub started: u64,
    /// Absent while the program runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<Exit>,
    /// Empty until the program sets one.
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreground: Option<Process>,
    /// Absent until the program reports one, and after it clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Process {
    pub pid: u32,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
    /// A state from a newer core.
    #[serde(other)]
    Other,
}

impl State {
    /// The name it has in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Working => "working",
            State::Done => "done",
            State::Blocked => "blocked",
            State::Error => "error",
            State::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    Permission,
    Question,
    Auth,
    /// A kind from a newer core.
    #[serde(other)]
    Other,
}

impl StatusKind {
    /// The name it has in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            StatusKind::Permission => "permission",
            StatusKind::Question => "question",
            StatusKind::Auth => "auth",
            StatusKind::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Status {
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StatusKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A stable name for the program, such as `claude-code`, for grouping and icons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Unix milliseconds when the core read the report that gave this state. A repeated
    /// report of the same status keeps the earlier value.
    #[serde(default)]
    pub changed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct WaitParams {
    pub id: String,
    /// The wait ends when the status is any of these. Not empty.
    pub status: Vec<State>,
    /// Without it the call waits until the status holds or the program exits.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// Only a status the program reported after the latest `terminal.input` counts, so a
    /// `send` followed by a `wait` does not see the state from before the program read it.
    #[serde(default)]
    pub since_input: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct LabelParams {
    pub id: String,
    /// A key is not empty and has no `=`. A key cannot be in both `set` and `remove`.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
    /// Keys the terminal does not have are ignored.
    #[serde(default)]
    pub remove: Vec<String>,
}

/// How a connection takes part in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// May resize. The control viewer that most recently typed or got focus decides the size.
    Control,
    /// Sees the screen and never affects the size.
    Observe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct AttachParams {
    pub id: String,
    pub role: Role,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_str_is_the_name_in_json() {
        fn name<T: Serialize>(v: T) -> serde_json::Value {
            serde_json::to_value(v).unwrap()
        }
        for s in [
            State::Idle,
            State::Working,
            State::Done,
            State::Blocked,
            State::Error,
            State::Other,
        ] {
            assert_eq!(name(s), s.as_str());
        }
        for k in [
            StatusKind::Permission,
            StatusKind::Question,
            StatusKind::Auth,
            StatusKind::Other,
        ] {
            assert_eq!(name(k), k.as_str());
        }
    }
}
