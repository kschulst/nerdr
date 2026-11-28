use crate::hub::Outgoing;
use crate::screen::{diff, Frame};
use nerdr_core_protocol::methods::{NotificationType, TerminalScreen};
use nerdr_core_protocol::rpc::JsonRpc;
use nerdr_core_protocol::screen::ScreenParams;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Write};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// What the writer thread has not sent yet for one terminal. A newer screen replaces an older
/// one, so a client that reads slowly skips the states in between and memory stays bounded.
pub enum Pending {
    Frame { frame: Arc<Frame>, full: bool },
    Forget,
}

#[derive(Default)]
struct Inner {
    pending: BTreeMap<u64, Pending>,
    woken: bool,
}

/// One per connection. The hub fills it and the writer thread empties it.
#[derive(Default)]
pub struct Slots(Mutex<Inner>);

impl Slots {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `full` stays until the writer has taken it, also when newer screens replace the frame.
    fn put(&self, id: u64, frame: Arc<Frame>, full: bool, out: &Sender<Outgoing>) {
        let mut inner = self.lock();
        let full = full
            || matches!(
                inner.pending.get(&id),
                Some(Pending::Frame { full: true, .. } | Pending::Forget)
            );
        inner.pending.insert(id, Pending::Frame { frame, full });
        Self::wake(&mut inner, out);
    }

    fn forget(&self, id: u64, out: &Sender<Outgoing>) {
        let mut inner = self.lock();
        inner.pending.insert(id, Pending::Forget);
        Self::wake(&mut inner, out);
    }

    /// At most one wake-up waits in the channel, however many screens arrive.
    fn wake(inner: &mut Inner, out: &Sender<Outgoing>) {
        if !std::mem::replace(&mut inner.woken, true) {
            let _ = out.send(Outgoing::Screens);
        }
    }

    /// The writer takes before it drains replies, so a screen it sees was put after the reply
    /// that precedes it was queued.
    pub fn take(&self) -> BTreeMap<u64, Pending> {
        let mut inner = self.lock();
        inner.woken = false;
        std::mem::take(&mut inner.pending)
    }
}

/// How the hub reaches one connection's writer.
#[derive(Clone)]
pub struct Outlet {
    slots: Arc<Slots>,
    out: Sender<Outgoing>,
}

impl Outlet {
    pub fn new(slots: Arc<Slots>, out: Sender<Outgoing>) -> Outlet {
        Outlet { slots, out }
    }

    pub fn put(&self, id: u64, frame: Arc<Frame>, full: bool) {
        self.slots.put(id, frame, full, &self.out);
    }

    pub fn forget(&self, id: u64) {
        self.slots.forget(id, &self.out);
    }
}

#[derive(Serialize)]
struct Notification<'a> {
    jsonrpc: JsonRpc,
    method: &'static str,
    params: &'a ScreenParams,
}

/// What this connection was last sent, per terminal, as the base for the next diff.
pub type Sent = HashMap<u64, Arc<Frame>>;

pub fn flush(
    pending: BTreeMap<u64, Pending>,
    sent: &mut Sent,
    out: &mut impl Write,
) -> io::Result<()> {
    for (id, pending) in pending {
        let (frame, full) = match pending {
            Pending::Forget => {
                sent.remove(&id);
                continue;
            }
            Pending::Frame { frame, full } => (frame, full),
        };
        let old = if full { None } else { sent.get(&id) };
        if let Some(params) = diff(&format!("t{id}"), old.map(|f| &**f), &frame) {
            let line = Notification {
                jsonrpc: JsonRpc,
                method: TerminalScreen::NAME,
                params: &params,
            };
            serde_json::to_writer(&mut *out, &line)?;
            out.write_all(b"\n")?;
        }
        sent.insert(id, frame);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nerdr_core_protocol::screen::{Row, Run, Screen, Style};
    use std::sync::mpsc::{channel, Receiver};

    fn frame(text: &str) -> Arc<Frame> {
        let row = Row {
            runs: vec![Run {
                text: text.into(),
                width: 1,
                cluster: false,
                style: Style::default(),
            }],
            wrapped: false,
        };
        Arc::new(Frame {
            top: 0,
            cols: 10,
            lines: vec![Arc::new(row), Arc::new(Row::default())],
            cursor: Default::default(),
            modes: Default::default(),
            colors: Default::default(),
        })
    }

    fn setup() -> (Outlet, Arc<Slots>, Receiver<Outgoing>) {
        let (tx, rx) = channel();
        let slots = Arc::new(Slots::default());
        (Outlet::new(slots.clone(), tx), slots, rx)
    }

    fn written(pending: BTreeMap<u64, Pending>, sent: &mut Sent) -> Vec<ScreenParams> {
        let mut bytes = Vec::new();
        flush(pending, sent, &mut bytes).unwrap();
        let mut lines = Vec::new();
        for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let value: serde_json::Value = serde_json::from_slice(line).unwrap();
            assert_eq!(value["method"], "terminal.screen");
            assert!(value.get("id").is_none());
            lines.push(serde_json::from_value(value["params"].clone()).unwrap());
        }
        lines
    }

    fn rebuilt(updates: Vec<ScreenParams>) -> Screen {
        let mut screen = Screen::default();
        for u in updates {
            screen.apply(u);
        }
        screen
    }

    #[test]
    fn a_slow_writer_gets_only_the_newest_screen() {
        let (outlet, slots, _rx) = setup();
        for text in ["one", "two", "three"] {
            outlet.put(1, frame(text), false);
        }
        let updates = written(slots.take(), &mut Sent::new());
        assert_eq!(updates.len(), 1);
        assert!(updates[0].full);
        assert_eq!(updates[0].id, "t1");
        assert_eq!(rebuilt(updates).rows[0].runs[0].text, "three");
    }

    #[test]
    fn later_screens_are_sent_as_changes_from_what_the_client_has() {
        let (outlet, slots, _rx) = setup();
        let mut sent = Sent::new();
        outlet.put(1, frame("one"), true);
        let first = written(slots.take(), &mut sent);
        outlet.put(1, frame("two"), false);
        outlet.put(1, frame("three"), false);
        let second = written(slots.take(), &mut sent);
        assert!(!second[0].full);
        assert_eq!(second[0].lines.len(), 1);
        let screen = rebuilt(first.into_iter().chain(second).collect());
        assert_eq!(screen.rows[0].runs[0].text, "three");
    }

    #[test]
    fn a_screen_the_client_has_is_not_sent_again() {
        let (outlet, slots, _rx) = setup();
        let mut sent = Sent::new();
        let f = frame("same");
        outlet.put(1, f.clone(), false);
        written(slots.take(), &mut sent);
        outlet.put(1, f, false);
        assert!(written(slots.take(), &mut sent).is_empty());
    }

    #[test]
    fn only_one_wake_is_queued() {
        let (outlet, slots, rx) = setup();
        outlet.put(1, frame("a"), false);
        outlet.put(1, frame("b"), false);
        outlet.put(2, frame("c"), false);
        assert!(matches!(rx.try_recv(), Ok(Outgoing::Screens)));
        assert!(rx.try_recv().is_err());
        slots.take();
        outlet.put(1, frame("d"), false);
        assert!(matches!(rx.try_recv(), Ok(Outgoing::Screens)));
    }

    #[test]
    fn a_full_screen_stays_full_when_a_newer_one_replaces_it() {
        let (outlet, slots, _rx) = setup();
        let mut sent = Sent::new();
        outlet.put(1, frame("a"), false);
        written(slots.take(), &mut sent);
        outlet.put(1, frame("b"), true);
        outlet.put(1, frame("c"), false);
        assert!(written(slots.take(), &mut sent)[0].full);
    }

    #[test]
    fn forget_makes_the_next_screen_full() {
        let (outlet, slots, _rx) = setup();
        let mut sent = Sent::new();
        outlet.put(1, frame("a"), false);
        written(slots.take(), &mut sent);
        outlet.forget(1);
        outlet.put(1, frame("b"), false);
        assert!(written(slots.take(), &mut sent)[0].full);
    }

    #[test]
    fn forget_alone_sends_nothing_and_drops_what_was_sent() {
        let (outlet, slots, _rx) = setup();
        let mut sent = Sent::new();
        outlet.put(1, frame("a"), false);
        written(slots.take(), &mut sent);
        outlet.forget(1);
        assert!(written(slots.take(), &mut sent).is_empty());
        assert!(sent.is_empty());
    }
}
