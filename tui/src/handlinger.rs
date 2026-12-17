//! Handlingene: alt nerdr kan gjøre, søkbart, med tasten ved siden av, så
//! du kommer i gang uten å kunne tastene og lærer dem etter hvert.

use ratatui::crossterm::event::KeyCode;

use nerdr_client::search::score;
use crate::sokefelt::Søkefelt;
use crate::utseende::{Akse, Utseende};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handling {
    /// Som tasten etter prefikset.
    Prefiks(KeyCode),
    /// Aksen og verdien i utseende-menyen.
    Utseende(Akse, usize),
}

pub struct Oppføring {
    pub navn: String,
    pub tast: String,
    pub handling: Handling,
}

/// Rekkefølgen er den lista har uten søk, med det du oftest trenger først.
const PREFIKSTASTER: [(KeyCode, &str); 17] = [
    (KeyCode::Char('f'), "ny sesjon"),
    (KeyCode::Char('F'), "ny chat"),
    (KeyCode::Char('r'), "hent samtale"),
    (KeyCode::Char('c'), "ny terminal"),
    (KeyCode::Char('w'), "tilbake til agentlista"),
    (KeyCode::Char(')'), "neste sesjon"),
    (KeyCode::Char('('), "forrige sesjon"),
    (KeyCode::Char('$'), "nytt navn på sesjonen"),
    (KeyCode::Char('n'), "neste fane"),
    (KeyCode::Char('p'), "forrige fane"),
    (KeyCode::Char('l'), "siste fane"),
    (KeyCode::Char('['), "kopimodus"),
    (KeyCode::Char('&'), "lukk"),
    (KeyCode::Char('b'), "agentlista som stripe"),
    (KeyCode::Char('u'), "innstillinger"),
    (KeyCode::Char('?'), "hjelp"),
    (KeyCode::Char('d'), "avslutt"),
];

pub struct Handlinger {
    alle: Vec<Oppføring>,
    pub felt: Søkefelt,
}

impl Handlinger {
    pub fn ny(prefiks: &str, utseende: &Utseende) -> Handlinger {
        let mut alle: Vec<Oppføring> = PREFIKSTASTER
            .iter()
            .map(|&(kode, navn)| Oppføring {
                navn: navn.into(),
                tast: format!("{prefiks} {}", crate::taster::vis(kode)),
                handling: Handling::Prefiks(kode),
            })
            .collect();
        for akse in Akse::ALLE {
            for (i, verdi) in akse.verdier().iter().enumerate() {
                let valgt = utseende.gjelder(akse) && utseende.indeks(akse) == i;
                alle.push(Oppføring {
                    navn: verdi.navn.into(),
                    tast: if valgt { "✓".into() } else { String::new() },
                    handling: Handling::Utseende(akse, i),
                });
            }
        }
        Handlinger { alle, felt: Søkefelt::default() }
    }

    pub fn antall(&self) -> usize {
        self.alle.len()
    }

    /// Oppføringene søket treffer, best først, med tegnindeksene det traff.
    /// Like gode beholder rekkefølgen.
    pub fn treff(&self) -> Vec<(&Oppføring, Vec<usize>)> {
        let mut treff: Vec<(i32, &Oppføring, Vec<usize>)> = self
            .alle
            .iter()
            .filter_map(|k| {
                let (poeng, tegn) = score(&self.felt.søk, &k.navn)?;
                Some((poeng, k, tegn))
            })
            .collect();
        treff.sort_by_key(|(poeng, ..)| -poeng);
        treff.into_iter().map(|(_, k, tegn)| (k, tegn)).collect()
    }

    pub fn valgt(&self) -> Option<Handling> {
        self.treff().get(self.felt.valgt).map(|(k, _)| k.handling)
    }
}

#[cfg(test)]
mod tester {
    use super::*;
    use crate::bokser::Rammer;

    #[test]
    fn søket_finner_handlingen_med_tasten() {
        let mut h = Handlinger::ny("C-b", &Utseende::ny(Rammer::Linjer));
        h.felt.skriv("kopimodus");
        let (k, _) = &h.treff()[0];
        assert_eq!((k.navn.as_str(), k.tast.as_str()), ("kopimodus", "C-b ["));
        h.felt.søk.clear();
        h.felt.skriv("sesjon");
        assert_eq!(h.valgt(), Some(Handling::Prefiks(KeyCode::Char('f'))));
    }

    #[test]
    fn utseendet_som_er_valgt_står_som_valgt() {
        let h = Handlinger::ny("C-b", &Utseende::ny(Rammer::Linjer));
        let linjer = h.alle.iter().find(|k| k.navn == "terminalen med linjer").unwrap();
        assert_eq!(linjer.tast, "✓");
        assert_eq!(h.alle.iter().find(|k| k.navn == "terminalen i boks").unwrap().tast, "");
    }
}
