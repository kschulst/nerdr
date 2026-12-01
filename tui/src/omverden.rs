//! Det `App` gjør utenfor seg selv. I testene er det en falsk som husker hva
//! som ble sendt, så en `App` kan lages uten kjerne, utklippstavle og register.

use std::io;
use std::path::PathBuf;

use nerdr_kjerne::kobling::Kobling;
use nerdr_kjerne::register::{self, Registrert};
use serde_json::Value;

use crate::markering;

pub trait Omverden {
    /// Svaret kommer som en `Melding::Svar` med id-en kallet gir tilbake.
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64>;
    fn kopier(&mut self, tekst: &str) -> bool;
    /// Samtalen til Claude-en med denne pid-en, fra registeret.
    fn samtale(&self, pid: u32) -> Option<Registrert>;
    /// Claude-er i registeret som ingen terminal i kjernen har.
    fn utenfor_kjernen(&self, kjente_pid: &[u32]) -> usize;
}

pub struct Kjerne {
    kobling: Kobling,
    /// Registeret til Claude Code ligger i `sessions` her.
    konfig: PathBuf,
}

impl Kjerne {
    pub fn ny(kobling: Kobling, konfig: PathBuf) -> Kjerne {
        Kjerne { kobling, konfig }
    }
}

impl Omverden for Kjerne {
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64> {
        self.kobling.kall(metode, params)
    }

    fn kopier(&mut self, tekst: &str) -> bool {
        markering::kopier(tekst)
    }

    fn samtale(&self, pid: u32) -> Option<Registrert> {
        register::samtale(&self.konfig.join("sessions"), pid)
    }

    fn utenfor_kjernen(&self, kjente_pid: &[u32]) -> usize {
        register::utenfor_kjernen(&self.konfig.join("sessions"), kjente_pid)
    }
}
