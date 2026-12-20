use std::collections::HashMap;
use std::io;
use std::sync::mpsc;

use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use nerdr_client::id::TerminalId;
use nerdr_core_protocol::Method;
use nerdr_client::link::{self, CallId, ConnectError, Link, Message, VersionMismatch};

/// What a reply is for. Replies to everything else are only checked for errors.
#[derive(Debug, Clone)]
pub enum Pending {
    Start,
    Attach,
    List,
    /// The list at the moment the subscription starts.
    Subscribe,
    /// History rows for the terminal with this id.
    Scrollback(TerminalId),
}

pub struct Core {
    link: Link,
    pending: HashMap<CallId, Pending>,
}

/// The client's errors are English, and the text in the window and on stderr is Norwegian.
fn norwegian_error(error: ConnectError) -> io::Error {
    match error {
        ConnectError::CoreNotRunnable { binary, source } => io::Error::new(
            source.kind(),
            format!("Fant ikke eller kunne ikke starte {}: {source}", binary.display()),
        ),
        ConnectError::CoreFailed { message, .. } if !message.is_empty() => io::Error::other(message),
        ConnectError::CoreFailed { binary, status, .. } => {
            io::Error::other(format!("{} avsluttet med {status}", binary.display()))
        }
        ConnectError::CoreDidNotStart => io::Error::other("kjernen startet ikke"),
        ConnectError::HelloFailed(error) => io::Error::other(format!("hello mot kjernen feilet: {error}")),
        ConnectError::Io(error) => error,
    }
}

/// Messages come in batches, so a flood of screen updates is one redraw and not one each.
pub fn connect() -> io::Result<(Core, UnboundedReceiver<Vec<Message>>)> {
    batched(link::connect())
}

pub fn connect_at(socket: &std::path::Path, binary: &std::path::Path) -> io::Result<(Core, UnboundedReceiver<Vec<Message>>)> {
    batched(link::connect_with(socket, binary, true))
}

fn batched(connected: Result<(Link, mpsc::Receiver<Message>), ConnectError>) -> io::Result<(Core, UnboundedReceiver<Vec<Message>>)> {
    let (link, messages) = connected.map_err(norwegian_error)?;
    let (tx, rx) = unbounded();
    std::thread::Builder::new()
        .name("core-batches".into())
        .spawn(move || forward(messages, tx))?;
    Ok((Core { link, pending: HashMap::new() }, rx))
}

fn forward(messages: mpsc::Receiver<Message>, tx: futures::channel::mpsc::UnboundedSender<Vec<Message>>) {
    while let Ok(first) = messages.recv() {
        let mut batch = vec![first];
        while batch.len() < 1024
            && let Ok(m) = messages.try_recv()
        {
            batch.push(m);
        }
        if tx.unbounded_send(batch).is_err() {
            return;
        }
    }
}

impl Core {
    pub fn call<M: Method>(&mut self, params: M::Params, pending: Option<Pending>) {
        match self.link.call::<M>(&params) {
            Ok(id) => {
                if let Some(p) = pending {
                    self.pending.insert(id, p);
                }
            }
            Err(e) => eprintln!("nerdr-app: {} failed: {e}", M::NAME),
        }
    }

    pub fn version_mismatch(&self) -> Option<&VersionMismatch> {
        self.link.version_mismatch()
    }

    pub fn take(&mut self, id: CallId) -> Option<Pending> {
        self.pending.remove(&id)
    }
}
