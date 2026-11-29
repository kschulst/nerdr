pub mod connection;
pub mod display;
pub mod events;
pub mod input;
pub mod methods;
pub mod paths;
pub mod rpc;
pub mod screen;
pub mod session;
pub mod terminal;

#[cfg(test)]
mod schema;

pub use connection::{Connection, Error};
pub use methods::{Method, NotificationType, METHODS, NOTIFICATIONS, PROTOCOL_VERSION};
pub use paths::{session, socket_path};
pub use rpc::{ErrorKind, RpcError};
