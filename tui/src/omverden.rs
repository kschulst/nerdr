//! Det `App` gjør utenfor seg selv. I testene er det en falsk som husker hva
//! som ble sendt, så en `App` kan lages uten kjerne, utklippstavle og register.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex};

use nerdr_client::agent::Registered;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::event::Event;
use nerdr_client::link::{CallId, Link, Message};
use nerdr_client::roster::Registry;
use nerdr_core_protocol::rpc::RpcError;
use serde_json::Value;

use crate::markering;

/// Det kjernen melder, med svarene merket med tallet `Omverden::kall` ga.
pub enum Melding {
    Svar { id: u64, svar: Result<Value, RpcError> },
    Hendelse(Event),
    Ugyldig,
    Lukket(String),
}

pub trait Omverden {
    /// Svaret kommer som en `Melding::Svar` med tallet kallet gir tilbake.
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64>;
    fn kopier(&mut self, tekst: &str) -> bool;
    /// Samtalen til Claude-en med denne pid-en, fra registeret.
    fn registrert(&self, pid: u32) -> Option<Registered>;
    /// Claude-er i registeret som ingen terminal i kjernen har.
    fn utenfor_kjernen(&self, kjente_pid: &[u32]) -> usize;
}

/// Registeret som det `Roster` slår opp i.
pub struct Register<'a>(pub &'a dyn Omverden);

impl Registry for Register<'_> {
    fn registered(&self, pid: u32) -> Option<Registered> {
        self.0.registrert(pid)
    }
}

type Kall = Arc<Mutex<HashMap<CallId, u64>>>;

pub struct Kjerne {
    link: Link,
    claude_code: ClaudeCode,
    neste: u64,
    /// `CallId` gir ikke tallet, så tallene `App` venter på, holdes her.
    kall: Kall,
}

/// Gjør `Message` fra lesetråden om til `Melding`.
#[derive(Clone)]
pub struct Oversetter(Kall);

impl Kjerne {
    pub fn ny(link: Link, claude_code: ClaudeCode) -> (Kjerne, Oversetter) {
        let kall = Kall::default();
        (Kjerne { link, claude_code, neste: 0, kall: kall.clone() }, Oversetter(kall))
    }
}

impl Oversetter {
    pub fn melding(&self, melding: Message) -> Melding {
        match melding {
            Message::Reply { id, result } => {
                // Svaret kan komme før `kall` har lagt inn tallet, men låsen
                // holdes til det er lagt inn.
                let tall = self.0.lock().unwrap().remove(&id);
                Melding::Svar { id: tall.unwrap_or(u64::MAX), svar: result }
            }
            Message::Event(e) => Melding::Hendelse(e),
            Message::Invalid(_) => Melding::Ugyldig,
            Message::Closed(grunn) => Melding::Lukket(grunn),
        }
    }
}

impl Omverden for Kjerne {
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64> {
        let mut kall = self.kall.lock().unwrap();
        let id = self.link.call_value(metode, params)?;
        self.neste += 1;
        kall.insert(id, self.neste);
        Ok(self.neste)
    }

    fn kopier(&mut self, tekst: &str) -> bool {
        markering::kopier(tekst)
    }

    fn registrert(&self, pid: u32) -> Option<Registered> {
        self.claude_code.registered(pid)
    }

    fn utenfor_kjernen(&self, kjente_pid: &[u32]) -> usize {
        self.claude_code.outside_core(kjente_pid)
    }
}
