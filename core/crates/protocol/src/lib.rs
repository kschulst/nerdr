pub mod connection;
pub mod display;
pub mod input;
pub mod methods;
pub mod paths;
pub mod rpc;
pub mod terminal;

#[cfg(test)]
mod schema;

pub use connection::{Connection, Error};
pub use methods::{Method, METHODS, PROTOCOL_VERSION};
pub use paths::{session, socket_path};
pub use rpc::{ErrorKind, RpcError};
