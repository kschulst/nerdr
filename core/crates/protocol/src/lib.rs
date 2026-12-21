pub mod connection;
pub mod display;
pub mod events;
pub mod identity;
pub mod input;
pub mod methods;
pub mod paths;
pub mod restore;
pub mod rpc;
pub mod screen;
pub mod session;
pub mod terminal;

#[cfg(test)]
mod schema;

/// The crates under `core/` share a version of their own, raised only when the core
/// changes, so a client can tell whether the core it bundles is the one running.
pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use connection::{Connection, Error};
pub use methods::{Method, NotificationType, METHODS, NOTIFICATIONS, PROTOCOL_VERSION};
pub use paths::{session, socket_path};
pub use rpc::{ErrorKind, RpcError};
