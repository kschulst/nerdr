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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct IdParams {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Terminal {
    /// `t1`, `t2` and so on. Never reused within one core.
    pub id: String,
    pub command: Vec<String>,
    /// The directory the program started in.
    pub cwd: String,
    pub pid: u32,
    pub cols: u16,
    pub rows: u16,
    pub labels: BTreeMap<String, String>,
    /// Unix time in milliseconds.
    pub started: u64,
    /// Absent while the program runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<Exit>,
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
