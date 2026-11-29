use crate::methods::{Hello, HelloParams, HelloResult, Method, PROTOCOL_VERSION};
use crate::rpc::{JsonRpc, Notification, Outcome, Request, Response, RpcError};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Json(serde_json::Error),
    Rpc(RpcError),
    /// The core closed the connection.
    Closed,
    /// The reply is not the one this call is waiting for.
    Protocol(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Json(e) => write!(f, "{e}"),
            Error::Rpc(e) => write!(f, "{e}"),
            Error::Closed => write!(f, "the core closed the connection"),
            Error::Protocol(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Error {
        Error::Json(e)
    }
}

enum Message {
    Notification(Notification),
    Response(Response),
}

/// Blocking, one request at a time. Notifications that arrive while a call waits
/// for its reply are kept for `notification`.
pub struct Connection {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    next_id: u64,
    notifications: VecDeque<Notification>,
    /// Kept across calls so a read timeout in the middle of a line loses nothing.
    partial: Vec<u8>,
}

impl Connection {
    pub fn connect(path: &Path) -> io::Result<Connection> {
        Connection::new(UnixStream::connect(path)?)
    }

    /// The caller sets timeouts on the stream first if it wants any.
    pub fn new(stream: UnixStream) -> io::Result<Connection> {
        Ok(Connection {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
            next_id: 1,
            notifications: VecDeque::new(),
            partial: Vec::new(),
        })
    }

    pub fn call<M: Method>(&mut self, params: &M::Params) -> Result<M::Result, Error> {
        let value = self.request(M::NAME, serde_json::to_value(params)?)?;
        Ok(serde_json::from_value(value)?)
    }

    /// The result as the core sent it, including fields this client does not know.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.next_id;
        self.next_id += 1;
        let request = Request {
            jsonrpc: JsonRpc,
            id: Some(id.into()),
            method: method.into(),
            params,
        };
        let mut line = serde_json::to_string(&request)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;

        loop {
            match self.read_message()? {
                Message::Notification(n) => self.notifications.push_back(n),
                Message::Response(response) => {
                    if response.id != id {
                        return Err(Error::Protocol(format!(
                            "expected a reply to {id}, got {}",
                            response.id
                        )));
                    }
                    return match response.outcome {
                        Outcome::Result(value) => Ok(value),
                        Outcome::Error(e) => Err(Error::Rpc(e)),
                    };
                }
            }
        }
    }

    /// The next notification, in the order the core sent them. Blocks until one
    /// arrives; a read timeout on the stream makes it return `Error::Io`.
    pub fn notification(&mut self) -> Result<Notification, Error> {
        if let Some(n) = self.notifications.pop_front() {
            return Ok(n);
        }
        match self.read_message()? {
            Message::Notification(n) => Ok(n),
            Message::Response(r) => Err(Error::Protocol(format!(
                "got a reply to {} while waiting for a notification",
                r.id
            ))),
        }
    }

    fn read_message(&mut self) -> Result<Message, Error> {
        if self.reader.read_until(b'\n', &mut self.partial)? == 0 {
            return Err(Error::Closed);
        }
        if self.partial.last() != Some(&b'\n') {
            return Err(Error::Closed);
        }
        let bytes = std::mem::take(&mut self.partial);
        let line = String::from_utf8(bytes)
            .map_err(|e| Error::Protocol(format!("the core sent invalid UTF-8: {e}")))?;
        let value: Value = serde_json::from_str(&line)?;
        if value.get("method").is_some() && value.get("id").is_none() {
            Ok(Message::Notification(serde_json::from_value(value)?))
        } else {
            Ok(Message::Response(serde_json::from_value(value)?))
        }
    }

    pub fn hello(&mut self) -> Result<HelloResult, Error> {
        self.call::<Hello>(&HelloParams {
            version: PROTOCOL_VERSION,
        })
    }
}
