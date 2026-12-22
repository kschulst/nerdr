use std::collections::HashMap;
use std::io;
use std::sync::mpsc;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use nerdr_client::id::TerminalId;
use nerdr_core_protocol::Method;
use nerdr_client::link::{self, CallId, ConnectError, Link, Message, VersionMismatch};

/// What a reply is for. Replies to everything else are only checked for errors.
#[derive(Debug, Clone)]
pub enum Pending {
    Start,
    /// With the pid it had when the view connects again, which a core that started over
    /// does not have.
    Attach(Option<u32>),
    List,
    /// The list at the moment the subscription starts.
    Subscribe,
    /// History rows for the terminal with this id.
    Scrollback(TerminalId),
}

pub struct Core {
    /// Which core this is, for what goes to it on a connection of its own.
    address: link::Core,
    link: Link,
    pending: HashMap<CallId, Pending>,
    /// The view reads one stream, so the link of a core that takes over writes to it too.
    batches: UnboundedSender<Vec<Message>>,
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
pub fn connect(address: &link::Core) -> io::Result<(Core, UnboundedReceiver<Vec<Message>>)> {
    let (link, messages) = link::connect(address).map_err(norwegian_error)?;
    let (tx, rx) = unbounded();
    let core = Core { address: address.clone(), link, pending: HashMap::new(), batches: tx.clone() };
    std::thread::Builder::new()
        .name("core-batches".into())
        .spawn(move || forward(messages, tx))?;
    Ok((core, rx))
}

/// Where a view finds its core again after the connection closed.
pub struct Again {
    address: link::Core,
    batches: UnboundedSender<Vec<Message>>,
}

impl Again {
    /// `None` while no core listens.
    pub fn connect(&self) -> io::Result<Option<Core>> {
        let Some((link, messages)) = link::connect_if_up(&self.address).map_err(norwegian_error)? else {
            return Ok(None);
        };
        let tx = self.batches.clone();
        std::thread::Builder::new()
            .name("core-batches".into())
            .spawn(move || forward(messages, tx))?;
        Ok(Some(Core { address: self.address.clone(), link, pending: HashMap::new(), batches: self.batches.clone() }))
    }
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

    pub fn again(&self) -> Again {
        Again { address: self.address.clone(), batches: self.batches.clone() }
    }

    pub fn address(&self) -> &link::Core {
        &self.address
    }

    pub fn version_mismatch(&self) -> Option<&VersionMismatch> {
        self.link.version_mismatch()
    }

    pub fn take(&mut self, id: CallId) -> Option<Pending> {
        self.pending.remove(&id)
    }
}
