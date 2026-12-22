//! The client side of nerdr-core: the terminals as nerdr sees them, the Claudes
//! in them, and what waits for you. The app, the TUI and the commands use it, and
//! each decides how to show it.

pub mod agent;
pub mod claude_code;
pub mod cleanup;
pub mod cores;
pub mod dirs;
pub mod event;
pub mod history;
pub mod id;
pub mod launch;
pub mod link;
pub mod list;
pub mod repo;
pub mod restore;
pub mod roster;
pub mod search;
pub mod terminal;
pub mod text;
pub mod time;
