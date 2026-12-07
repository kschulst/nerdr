use serde::{Deserialize, Serialize};

/// A group of terminals with a name. Exists while it has a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Session {
    /// `s1`, `s2` and so on. Never reused within one core.
    pub id: String,
    /// Unique among the sessions that exist.
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct SessionListResult {
    pub sessions: Vec<Session>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct RenameParams {
    /// A session, or a terminal whose session gets the name.
    pub id: String,
    /// Not blank, no control characters. `name_taken` when another session has it.
    pub name: String,
}
