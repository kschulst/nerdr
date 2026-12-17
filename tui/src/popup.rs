//! Det nerdr viser over resten og tar tastene til. Bare én om gangen, så
//! rekkefølgen mellom dem kan ikke bli ulik på ulike steder.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::Spørsmål;
use crate::handlinger::Handlinger;
use nerdr_client::id::SessionId;
use crate::sokefelt::{Felttast, Søkefelt, Søketast};
use crate::utseende::Akse;
use crate::velger::Velger;

pub enum Popup {
    Hjelp(u16),
    Utseende(Akse),
    Spør(Spørsmål),
    Handlinger(Handlinger),
    Velger(Velger),
    Navn(Navnefelt),
}

/// Nytt navn på sesjonen med id-en `sesjon`.
pub struct Navnefelt {
    pub sesjon: SessionId,
    pub felt: Søkefelt,
    /// Hvorfor navnet ikke ble tatt imot, til du endrer det.
    pub feil: Option<String>,
}

/// `side` er antall rader en sidetast flytter. `buffer` eier tegnet i en
/// tast med tekst.
fn felttast(k: KeyEvent, side: isize, buffer: &mut [u8; 4]) -> Option<Felttast<'_>> {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    Some(match k.code {
        KeyCode::Esc => Felttast::Lukk,
        KeyCode::Char('c') if ctrl => Felttast::Lukk,
        KeyCode::Enter => Felttast::Velg,
        KeyCode::Char('r') if ctrl => Felttast::Bytt,
        KeyCode::PageUp => Felttast::Side(-side),
        KeyCode::PageDown => Felttast::Side(side),
        KeyCode::Up => Felttast::Opp,
        KeyCode::Char('p' | 'k') if ctrl => Felttast::Opp,
        KeyCode::Down => Felttast::Ned,
        KeyCode::Char('n' | 'j') if ctrl => Felttast::Ned,
        KeyCode::Char('u') if ctrl => Felttast::Tøm,
        KeyCode::Backspace => Felttast::Slett,
        KeyCode::Char(c) if !ctrl => Felttast::Tekst(c.encode_utf8(buffer)),
        _ => return None,
    })
}

impl Popup {
    pub fn felt(&mut self) -> Option<&mut Søkefelt> {
        match self {
            Popup::Handlinger(h) => Some(&mut h.felt),
            Popup::Velger(v) => Some(&mut v.felt),
            Popup::Navn(n) => Some(&mut n.felt),
            _ => None,
        }
    }

    pub fn antall_treff(&self) -> usize {
        match self {
            Popup::Handlinger(h) => h.treff().len(),
            Popup::Velger(v) => v.antall_treff(),
            _ => 0,
        }
    }

    /// Velgeren regner ut treffene når søket endres, handlingene hver gang de vises.
    fn søket_endret(&mut self) {
        match self {
            Popup::Velger(v) => v.finn_treff(),
            Popup::Navn(n) => n.feil = None,
            _ => {}
        }
    }

    pub fn søketast(&mut self, k: KeyEvent, side: isize) -> Søketast {
        let antall = self.antall_treff();
        let Some(felt) = self.felt() else { return Søketast::Ubrukt };
        let mut buffer = [0; 4];
        let Some(tast) = felttast(k, side, &mut buffer) else { return Søketast::Ubrukt };
        let tast = felt.tast(tast, antall);
        match (tast, &mut *self) {
            (Søketast::Endret, _) => self.søket_endret(),
            (Søketast::Bytt, Popup::Velger(v)) => v.bytt(),
            (Søketast::Bytt, _) => return Søketast::Ubrukt,
            _ => {}
        }
        tast
    }

    pub fn lim_inn(&mut self, tekst: &str) -> bool {
        let Some(felt) = self.felt() else { return false };
        felt.skriv(tekst);
        self.søket_endret();
        true
    }

    pub fn flytt(&mut self, steg: isize) {
        let antall = self.antall_treff();
        if let Some(felt) = self.felt() {
            felt.flytt(steg, antall);
        }
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn crossterm_tastene_blir_felttaster() {
        let (ingen, ctrl, mut b) = (KeyModifiers::NONE, KeyModifiers::CONTROL, [0; 4]);
        let mut oversatt = |kode, mods| felttast(KeyEvent::new(kode, mods), 5, &mut b).map(|t| format!("{t:?}"));
        assert_eq!(oversatt(KeyCode::Char('a'), ingen).as_deref(), Some("Tekst(\"a\")"));
        assert_eq!(oversatt(KeyCode::PageUp, ingen).as_deref(), Some("Side(-5)"));
        assert_eq!(oversatt(KeyCode::Char('j'), ctrl).as_deref(), Some("Ned"));
        assert_eq!(oversatt(KeyCode::Esc, ingen).as_deref(), Some("Lukk"));
        assert_eq!(oversatt(KeyCode::Char('c'), ctrl).as_deref(), Some("Lukk"));
        assert_eq!(oversatt(KeyCode::Char('x'), ctrl), None);
    }
}
