//! Søkefeltet i popupene: det som er skrevet, det valgte treffet og hvor langt
//! lista er rullet. Kopiert fra `nerdr-kjerne`, som slettes.

/// Søket, det valgte treffet og hvor langt lista er rullet.
#[derive(Default)]
pub struct Søkefelt {
    pub søk: String,
    pub valgt: usize,
    /// Første treff som vises.
    pub rull: usize,
}

impl Søkefelt {
    pub fn skriv(&mut self, tekst: &str) {
        self.søk.extend(tekst.chars().filter(|c| !c.is_control()));
        self.valgt = 0;
    }

    pub fn flytt(&mut self, steg: isize, antall: usize) {
        let siste = antall.saturating_sub(1) as isize;
        self.valgt = (self.valgt as isize + steg).clamp(0, siste) as usize;
    }
}

/// Tastene søkefeltet tar, uten å vite hvilken terminal de kommer fra.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Felttast<'a> {
    Lukk,
    Velg,
    /// Bytter mellom mapper og samtaler i velgeren.
    Bytt,
    Opp,
    Ned,
    /// Rader, negativt oppover.
    Side(isize),
    Slett,
    Tøm,
    Tekst(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Søketast {
    Lukk,
    Velg,
    Bytt,
    /// Søket er endret, så treffene må regnes ut på nytt.
    Endret,
    Flyttet,
    Ubrukt,
}

impl Søkefelt {
    /// `antall` er treffene søket har.
    pub fn tast(&mut self, tast: Felttast, antall: usize) -> Søketast {
        let mut flytt = |steg| {
            self.flytt(steg, antall);
            Søketast::Flyttet
        };
        match tast {
            Felttast::Lukk => Søketast::Lukk,
            Felttast::Velg => Søketast::Velg,
            Felttast::Bytt => Søketast::Bytt,
            Felttast::Opp => flytt(-1),
            Felttast::Ned => flytt(1),
            Felttast::Side(rader) => flytt(rader),
            Felttast::Slett => {
                self.søk.pop();
                self.valgt = 0;
                Søketast::Endret
            }
            Felttast::Tøm => {
                self.søk.clear();
                self.valgt = 0;
                Søketast::Endret
            }
            Felttast::Tekst(tekst) => {
                self.skriv(tekst);
                Søketast::Endret
            }
        }
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn å_skrive_og_slette_endrer_søket_og_nullstiller_valget() {
        let mut felt = Søkefelt { valgt: 3, ..Søkefelt::default() };
        assert_eq!(felt.tast(Felttast::Tekst("a"), 10), Søketast::Endret);
        assert_eq!((felt.søk.as_str(), felt.valgt), ("a", 0));
        felt.valgt = 2;
        assert_eq!(felt.tast(Felttast::Slett, 10), Søketast::Endret);
        assert_eq!((felt.søk.as_str(), felt.valgt), ("", 0));
        felt.skriv("abc");
        assert_eq!(felt.tast(Felttast::Tøm, 10), Søketast::Endret);
        assert_eq!(felt.søk, "");
    }

    #[test]
    fn valget_stopper_i_endene() {
        let mut felt = Søkefelt::default();
        felt.tast(Felttast::Opp, 10);
        assert_eq!(felt.valgt, 0);
        for _ in 0..3 {
            felt.tast(Felttast::Side(5), 10);
        }
        assert_eq!(felt.valgt, 9);
        felt.tast(Felttast::Ned, 10);
        assert_eq!(felt.valgt, 9);
    }
}
