//! Det `App` gjør utenfor seg selv. I testene er det en falsk som husker hva
//! som ble sendt, så en `App` kan lages uten kjerne, utklippstavle og register.

use std::io;

use nerdr_client::agent::Registered;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::event::Event;
use nerdr_client::link::{CloseReason, Link, Message};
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

pub struct Kjerne {
    link: Link,
    claude_code: ClaudeCode,
}

impl Kjerne {
    pub fn ny(link: Link, claude_code: ClaudeCode) -> Kjerne {
        Kjerne { link, claude_code }
    }
}

/// Gjør `Message` fra lesetråden om til `Melding`.
pub fn melding(melding: Message) -> Melding {
    match melding {
        Message::Reply { id, result } => Melding::Svar { id: id.get(), svar: result },
        Message::Event(e) => Melding::Hendelse(e),
        Message::Invalid(_) => Melding::Ugyldig,
        Message::Closed(grunn) => Melding::Lukket(lukkegrunn(&grunn)),
    }
}

fn lukkegrunn(grunn: &CloseReason) -> String {
    match grunn {
        CloseReason::CoreClosed => "Kjernen lukket tilkoblingen".to_string(),
        CloseReason::ReadFailed(feil) => format!("Leste ikke fra kjernen: {feil}"),
    }
}

impl Omverden for Kjerne {
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64> {
        Ok(self.link.call_value(metode, params)?.get())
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
