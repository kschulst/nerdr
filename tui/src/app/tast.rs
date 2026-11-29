//! Tastene, også i kopimodus.

use super::App;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Instant;
use crate::{Fokus, tegn};
use crate::kopimodus::{Innhold, Kopimodus, Utfall};
use crate::markering::Markering;
use crate::popup::{Popup, Søketast};
use crate::utseende::Akse;

impl App {
    /// Tasten nerdr har etter prefikset. Virker både fra lista og fra panen.
    pub(crate) fn prefikstast(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('w' | 's') if !ctrl => self.bytt_fokus(Fokus::Liste),
            KeyCode::Char(')') => self.bla(1),
            KeyCode::Char('(') => self.bla(-1),
            KeyCode::Char('n') if !ctrl => self.neste_vindu(1),
            KeyCode::Char('p') if !ctrl => self.neste_vindu(-1),
            KeyCode::Char('l') if !ctrl => {
                if let Some(forrige) = self.forrige_vindu.clone() {
                    self.vis_vindu(forrige);
                }
            }
            KeyCode::Char(c @ '0'..='9') => {
                let fane = self.faner().into_iter().nth(c as usize - '0' as usize).map(|t| t.id.clone());
                if let Some(id) = fane {
                    self.vis_vindu(id);
                }
            }
            KeyCode::Char('d') if !ctrl => self.ferdig = Some(String::new()),
            KeyCode::Char('b') if !ctrl => self.bytt_stripe(),
            KeyCode::Char('u') if !ctrl => self.popup = Some(Popup::Utseende(Akse::Kortdesign)),
            KeyCode::Char('?') => self.popup = Some(Popup::Hjelp(0)),
            KeyCode::Char(c @ ('f' | 'r')) if !ctrl => self.ny_sesjon(c == 'r'),
            KeyCode::Char('F') if !ctrl => self.ny_chat(),
            KeyCode::Char(':') => self.åpne_handlinger(),
            KeyCode::Char('[') => self.start_kopimodus(),
            KeyCode::Char('c') if !ctrl => self.ny_terminal(),
            KeyCode::Char('&') => {
                if let Some(t) = self.aktiv().cloned() {
                    self.lukk_sesjon(&t);
                }
            }
            _ => {}
        }
    }

    /// Flere terminaler i en sesjon kommer med fanene.
    pub(crate) fn ny_terminal(&mut self) {
        self.beskjed = Some(("ny terminal er ikke støttet ennå".into(), Instant::now()));
    }

    pub(crate) fn tast(&mut self, k: KeyEvent) -> bool {
        match &self.popup {
            None => {}
            Some(Popup::Hjelp(_)) => return self.hjelp_tast(k),
            Some(Popup::Utseende(akse)) => return self.utseende_tast(*akse, k),
            Some(Popup::Lukke(_)) => {
                if let Some(Popup::Lukke(lukke)) = self.popup.take()
                    && k.code == KeyCode::Char('y')
                {
                    self.lukk(&lukke);
                }
                return true;
            }
            Some(Popup::Handlinger(_) | Popup::Velger(_)) => return self.søk_tast(k),
        }
        if std::mem::take(&mut self.etter_prefiks) {
            self.prefikstast(k);
            return true;
        }
        if self.prefiks.er(&k) {
            self.etter_prefiks = true;
            return true;
        }
        if self.fokus == Fokus::Pane && self.aktiv_pane.kopimodus.is_some() {
            return self.kopitast(k);
        }
        // Tastene går ikke til terminalen ennå. Esc går ut, som C-b w.
        if self.fokus == Fokus::Pane {
            let markering = self.aktiv_pane.markering.take().is_some();
            if k.code == KeyCode::Esc {
                self.bytt_fokus(Fokus::Liste);
                return true;
            }
            return markering;
        }
        // Bokstaver i lista gjør ingenting utenom h, j, k og l, som pilene, så
        // den som ikke er vant til moduser, ikke trykker på noe uten å vite det.
        match k.code {
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.ferdig = Some(String::new())
            }
            KeyCode::Up | KeyCode::Char('k') => self.flytt(-1),
            KeyCode::Down | KeyCode::Char('j') => self.flytt(1),
            KeyCode::Left | KeyCode::Char('h') => return self.brett(true),
            KeyCode::Right | KeyCode::Char('l') => return self.brett(false),
            KeyCode::Enter if self.valgt_prosjekt().is_some_and(|p| self.brettet.contains(&p)) => return self.brett(false),
            KeyCode::Enter => self.gå_inn(),
            KeyCode::Esc if self.valgt.is_some() => self.bytt_fokus(Fokus::Pane),
            _ => return false,
        }
        true
    }

    pub(crate) fn hjelp_tast(&mut self, k: KeyEvent) -> bool {
        let steg = match k.code {
            KeyCode::Up | KeyCode::Char('k') => -1,
            KeyCode::Down | KeyCode::Char('j') => 1,
            _ => 0,
        };
        // Får hjelpen plass, lukker hver tast den, som hintet sier.
        if steg == 0 || tegn::hjelp_rull_maks(self) == 0 {
            self.popup = None;
        } else {
            self.rull_hjelp(steg);
        }
        true
    }

    pub(crate) fn utseende_tast(&mut self, akse: Akse, k: KeyEvent) -> bool {
        let steg = match k.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {
                self.popup = None;
                return true;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.popup = Some(Popup::Utseende(self.utseende.nabo(akse, -1)));
                return true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.popup = Some(Popup::Utseende(self.utseende.nabo(akse, 1)));
                return true;
            }
            KeyCode::Left | KeyCode::Char('h') => -1,
            KeyCode::Right | KeyCode::Char('l' | ' ') => 1,
            _ => return false,
        };
        self.utseende.endre(akse, steg);
        self.lagre_utseende(akse);
        true
    }

    pub(crate) fn søk_tast(&mut self, k: KeyEvent) -> bool {
        let side = tegn::menyrader(self) as isize;
        let Some(popup) = &mut self.popup else { return false };
        match popup.søketast(k, side) {
            Søketast::Lukk => self.popup = None,
            Søketast::Velg => self.velg_treff(),
            Søketast::Ubrukt => return false,
            Søketast::Bytt | Søketast::Endret | Søketast::Flyttet => {}
        }
        true
    }

    pub(crate) fn flytt_i_menyen(&mut self, steg: isize) {
        if let Some(popup) = &mut self.popup {
            popup.flytt(steg);
        }
    }

    /// Kopimodus på det som står på skjermen. Fra lista går du inn i panen først.
    pub(crate) fn start_kopimodus(&mut self) {
        self.bytt_fokus(Fokus::Pane);
        let (Some(innhold), Some(pane)) = (self.innhold(), self.aktiv().map(|p| p.id.clone())) else { return };
        self.aktiv_pane.markering = None;
        self.kopiert = None;
        self.aktiv_pane.kopimodus = Some(Kopimodus::ny(pane, &innhold, self.aktiv_pane.markør));
    }

    pub(crate) fn innhold(&self) -> Option<Innhold> {
        let pane = self.aktiv()?;
        let bilde = self.bilde.as_slice();
        Some(Innhold::ny(bilde, self.aktiv_pane.historie, self.aktiv_pane.rull, pane.bredde, pane.høyde))
    }

    pub(crate) fn kopitast(&mut self, k: KeyEvent) -> bool {
        let (Some(innhold), Some(modus)) = (self.innhold(), self.aktiv_pane.kopimodus.as_mut()) else { return false };
        match modus.tast(k, &innhold) {
            Utfall::Rull(rull) => self.rull_til(rull),
            Utfall::Kopier(markering) => {
                self.kopier(markering);
                self.avslutt_kopimodus();
            }
            Utfall::Ut => self.avslutt_kopimodus(),
            Utfall::Ingenting => return false,
        }
        true
    }

    /// Teksten tas fra det som står på skjermen, så det er ingen historikk.
    pub(crate) fn kopier(&mut self, markering: Markering) {
        let Some(bredde) = self.aktiv().map(|t| t.bredde) else { return };
        let tekst = markering.tekst(&self.bilde, 0, bredde);
        if !tekst.is_empty() && self.ut.kopier(&tekst) {
            self.kopiert = Some(Instant::now());
        }
    }

    /// Panen står nederst igjen etterpå.
    pub(crate) fn avslutt_kopimodus(&mut self) {
        self.aktiv_pane.kopimodus = None;
        self.rull_til(0);
    }

    /// Den du lager i kopimodus, eller den du drar med musen.
    pub(crate) fn vist_markering(&self) -> Option<&Markering> {
        self.aktiv_pane.kopimodus.as_ref().and_then(|k| k.markering.as_ref()).or(self.aktiv_pane.markering.as_ref())
    }
}
