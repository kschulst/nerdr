use crate::session::Session;
use crate::terminal::Terminal;
use serde::{Deserialize, Serialize};

/// What the previous core of this session ran when it stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct Previous {
    /// Unix ms when the core wrote the list.
    pub saved: u64,
    /// The terminals whose program was running, in the order they started. One whose program
    /// ended more than a few seconds before the core stopped is left out: someone ended it.
    pub terminals: Vec<Terminal>,
    /// The sessions of those terminals, for their names.
    pub sessions: Vec<Session>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct TakeResult {
    /// `None` when the previous core ran nothing, another call took it first, or this core has
    /// started a terminal.
    pub previous: Option<Previous>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub struct UpgradeParams {
    /// Absolute path to the nerdr-core to run.
    pub binary: String,
}
