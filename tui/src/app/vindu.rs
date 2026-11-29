//! Terminalen som vises, fanene i sesjonen og fokuset.

use super::App;
use nerdr_core_protocol::input::InputEvent;
use nerdr_core_protocol::screen::{CursorShape, Row};
use nerdr_kjerne::start;
use nerdr_kjerne::terminaler::Terminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use serde_json::json;
use std::time::Instant;
use crate::{AktivPane, Fokus, Ja, Spørsmål, Svar, bokser, historikk, nå_ms, tegn};
use crate::agent::Agent;
use crate::bokser::Boks;
use crate::popup::Popup;

impl App {
    /// Neste eller forrige sesjon i lista. Fra panen går du inn i den.
    pub(crate) fn bla(&mut self, steg: isize) {
        let inne = self.fokus == Fokus::Pane;
        // Via lista, så panen du forlater, merkes som sett.
        self.bytt_fokus(Fokus::Liste);
        let fra = self.valgt.as_ref().map(|t| t.id.clone());
        if let Some(neste) = self.sesjonsnabo(fra.as_deref(), steg) {
            self.velg(neste);
        }
        if inne {
            self.bytt_fokus(Fokus::Pane);
        }
    }

    /// Terminalene i sesjonen som vises, etter når de ble laget.
    pub(crate) fn faner(&self) -> Vec<&Terminal> {
        let Some(sesjon) = self.aktiv().map(|t| &t.sesjon) else { return Vec::new() };
        self.terminaler.iter().filter(|t| &t.sesjon == sesjon && !self.stoppet.contains(&t.id)).collect()
    }

    /// Fanen som tar over når terminalen som vises, fjernes: den før, ellers
    /// den første igjen i sesjonen.
    pub(crate) fn fane_etter_fjerning(&self, id: &str) -> Option<String> {
        if self.vist.as_deref() != Some(id) {
            return None;
        }
        let sesjon = &self.terminaler.iter().find(|t| t.id == id)?.sesjon;
        let ider: Vec<&str> = self.terminaler.iter().filter(|t| &t.sesjon == sesjon).map(|t| t.id.as_str()).collect();
        let plass = ider.iter().position(|i| *i == id)?;
        let andre: Vec<&str> = ider.iter().copied().filter(|i| *i != id).collect();
        andre.get(plass.saturating_sub(1)).map(|i| i.to_string())
    }

    pub(crate) fn neste_vindu(&mut self, steg: isize) {
        let faner: Vec<String> = self.faner().iter().map(|t| t.id.clone()).collect();
        let Some(i) = faner.iter().position(|v| Some(v) == self.vist.as_ref()) else { return };
        let neste = (i as isize + steg).rem_euclid(faner.len() as isize) as usize;
        self.vis_vindu(faner[neste].clone());
    }

    /// Viser en annen terminal. Står det en Claude i den, blir den valgt i lista.
    pub(crate) fn vis_vindu(&mut self, id: String) {
        if self.vist.as_ref() == Some(&id) {
            return;
        }
        let inne = self.fokus == Fokus::Pane;
        // Via lista, så Claude-en du forlater, merkes som sett.
        self.bytt_fokus(Fokus::Liste);
        match self.agent_terminaler.iter().find(|t| t.id == id).cloned() {
            Some(claude) => self.velg(claude),
            None => self.vis(id),
        }
        if inne {
            self.bytt_fokus(Fokus::Pane);
        }
    }

    /// Viser terminalen `id`. nerdr kobler fra den forrige og til denne som
    /// `control`, og så sender kjernen skjermen.
    pub(crate) fn vis(&mut self, id: String) {
        if self.vist.as_ref() == Some(&id) {
            return;
        }
        self.forrige_vindu = self.vist.replace(id.clone()).filter(|forrige| self.rå.iter().any(|t| &t.id == forrige));
        self.koble_fra();
        // En terminal som er avsluttet, har ingen skjerm å vise.
        if self.rå.iter().any(|t| t.id == id && t.exit.is_none()) {
            self.kall("terminal.attach", json!({ "id": id, "role": "control" }), Svar::Ingenting);
            self.festet = Some(id);
            // Fokus gir nerdr ledelsen, og størrelsen kommer etter det.
            if self.vert_fokus {
                self.fokus_til(true);
            }
        }
        self.nullstill_aktiv();
    }

    /// Når ingen terminal skal vises.
    pub(crate) fn vis_ingen(&mut self) {
        self.vist = None;
        self.koble_fra();
        self.nullstill_aktiv();
    }

    fn koble_fra(&mut self) {
        if let Some(id) = self.festet.take() {
            // En terminal som er stoppet, avsluttet eller borte, kobles fra av
            // seg selv, og kjernen svarer `not_found` på en som er fjernet.
            let lever = self.rå.iter().any(|t| t.id == id && t.exit.is_none()) && !self.stoppet.contains(&id);
            if lever {
                if self.vert_fokus {
                    self.skriv_til(&id, vec![InputEvent::Focus { focused: false }]);
                }
                self.kall("terminal.detach", json!({ "id": id }), Svar::Ingenting);
            }
        }
        self.sendt_størrelse = None;
    }

    /// Tastene, musen og det du limer inn, går til terminalen som vises.
    pub(crate) fn skriv(&mut self, hendelser: Vec<InputEvent>) {
        if let Some(id) = self.festet.clone().filter(|f| self.vist.as_ref() == Some(f)) {
            self.skriv_til(&id, hendelser);
        }
    }

    pub(crate) fn skriv_til(&mut self, id: &str, hendelser: Vec<InputEvent>) {
        self.kall("terminal.input", json!({ "id": id, "events": hendelser }), Svar::Ingenting);
    }

    /// Terminalen som vises, har fokus når vertsterminalen har det, også når
    /// tastene går til lista. Det tar ledelsen over størrelsen, og programmet
    /// får rapporten når det har bedt om den.
    pub(crate) fn fokus_til(&mut self, fokusert: bool) {
        self.skriv(vec![InputEvent::Focus { focused: fokusert }]);
    }

    /// Terminalen som vises, får størrelsen til boksen. Sendes bare når boksen
    /// eller terminalen har endret seg. Kjernen holder en størrelse fra en
    /// annen viewer til denne leder, så nerdr trenger ikke sende den på nytt.
    pub(crate) fn synk_størrelse(&mut self) {
        let Some(id) = self.festet.clone().filter(|f| self.vist.as_ref() == Some(f)) else { return };
        let Some(boks) = self.bokser().into_iter().next() else { return };
        let (bredde, høyde) = (boks.innhold.width, boks.innhold.height);
        if bredde == 0 || høyde == 0 || self.sendt_størrelse.as_ref() == Some(&(id.clone(), (bredde, høyde))) {
            return;
        }
        self.kall("terminal.resize", json!({ "id": id, "cols": bredde, "rows": høyde }), Svar::Ingenting);
        self.sendt_størrelse = Some((id, (bredde, høyde)));
    }

    /// Radene som vises i boksen, øverst først, også de i historikken når
    /// visningen er rullet opp. Er skjermen høyere enn boksen, er det radene som
    /// ender ved markøren, som i `nerdr-core view`.
    pub(crate) fn synlige(&self) -> Vec<Option<&Row>> {
        let høyde = self.bokser().first().map_or(0, |b| b.innhold.height);
        let topp = self.topplinje();
        (topp..topp + i64::from(høyde)).map(|linje| self.rad(linje)).collect()
    }

    /// Raden med dette nummeret, fra skjermen eller historikken.
    pub(crate) fn rad(&self, linje: i64) -> Option<&Row> {
        let skjerm = &self.aktiv_pane.skjerm;
        match usize::try_from(linje - skjerm.top as i64) {
            Ok(i) => skjerm.rows.get(i),
            Err(_) => self.aktiv_pane.historikk.rad(linje),
        }
    }

    /// Nummeret på øverste rad i boksen.
    pub(crate) fn topplinje(&self) -> i64 {
        historikk::topplinje(self.aktiv_pane.skjerm.top, self.første_rad(), self.aktiv_pane.rull)
    }

    /// Radene visningen kan rulles opp.
    pub(crate) fn historie(&self) -> u32 {
        historikk::historie(self.aktiv_pane.skjerm.top, self.aktiv_pane.historikk.start, self.første_rad())
    }

    /// Ber kjernen om radene som vises og ikke er hentet.
    pub(crate) fn hent_historikk(&mut self) {
        let høyde = self.bokser().first().map_or(0, |b| b.innhold.height);
        let topp = self.topplinje();
        self.hent_rader(topp..topp + i64::from(høyde), høyde);
    }

    /// Ber kjernen om radene markeringen dekker, så de er der når den kopieres,
    /// også etter at de har rullet ut av skjermen.
    pub(crate) fn hent_markering(&mut self) {
        let Some(linjer) = self.vist_markering().map(|m| m.linjer()) else { return };
        self.hent_rader(*linjer.start()..*linjer.end() + 1, 0);
    }

    /// `ekstra` er rader på hver side som hentes med, så hjulet ikke venter på
    /// hvert hakk.
    fn hent_rader(&mut self, rader: std::ops::Range<i64>, ekstra: u16) {
        let Some(id) = self.festet.clone().filter(|f| self.vist.as_ref() == Some(f)) else { return };
        let top = self.aktiv_pane.skjerm.top;
        if let Some((from, count)) = self.aktiv_pane.historikk.bestill(rader, top, ekstra) {
            self.kall("terminal.scrollback", json!({ "id": id, "from": from, "count": count }), Svar::Historikk { id: id.clone() });
        }
    }

    /// Første rad av skjermen som vises.
    pub(crate) fn første_rad(&self) -> usize {
        let høyde = self.bokser().first().map_or(0, |b| b.innhold.height);
        tegn::skjerm_utsnitt(&self.aktiv_pane.skjerm, høyde)
    }

    /// Markøren i boksen, når programmet viser den.
    pub(crate) fn markør(&self) -> Option<(u16, u16)> {
        let m = self.aktiv_pane.skjerm.cursor;
        let y = (m.y as usize).checked_sub(self.første_rad())?;
        m.visible.then_some((m.x, y as u16))
    }

    /// Formen programmet vil ha, så lenge tastene går dit.
    pub(crate) fn ønsket_markørform(&self) -> SetCursorStyle {
        if self.fokus != Fokus::Pane || self.popup.is_some() || self.aktiv_pane.rull > 0 {
            return SetCursorStyle::DefaultUserShape;
        }
        let m = self.aktiv_pane.skjerm.cursor;
        match (m.shape, m.blinking) {
            (CursorShape::Block, true) => SetCursorStyle::BlinkingBlock,
            (CursorShape::Block | CursorShape::BlockHollow, false) | (CursorShape::BlockHollow, _) => SetCursorStyle::SteadyBlock,
            (CursorShape::Underline, true) => SetCursorStyle::BlinkingUnderScore,
            (CursorShape::Underline, false) => SetCursorStyle::SteadyUnderScore,
            (CursorShape::Bar, true) => SetCursorStyle::BlinkingBar,
            (CursorShape::Bar, false) => SetCursorStyle::SteadyBar,
        }
    }

    pub(crate) fn velg(&mut self, t: Terminal) {
        let id = t.id.clone();
        self.peker = Some(id.clone());
        self.valgt = Some(t);
        self.liste_følger = true;
        self.vis(id);
    }

    /// Terminalen som vises, og som tastene går til.
    pub(crate) fn aktiv(&self) -> Option<&Terminal> {
        let vist = self.vist.as_ref()?;
        self.terminaler.iter().find(|t| &t.id == vist)
    }

    pub(crate) fn nullstill_aktiv(&mut self) {
        self.aktiv_pane = AktivPane::default();
    }

    /// Boksen terminalen som vises, står i.
    pub(crate) fn bokser(&self) -> Vec<Boks> {
        match &self.vist {
            Some(id) => vec![bokser::plasser(id, self.visning, self.utseende.paner)],
            None => Vec::new(),
        }
    }

    /// Størrelsen en ny terminal får, så den passer i boksen.
    pub(crate) fn start_størrelse(&self) -> Option<(u16, u16)> {
        let innhold = bokser::plasser("", self.visning, self.utseende.paner).innhold;
        (innhold.width > 0 && innhold.height > 0).then_some((innhold.width, innhold.height))
    }

    /// Terminalene som hører til samme sesjon som `t`, også `t`.
    fn sesjonens_terminaler(&self, t: &Terminal) -> Vec<&Terminal> {
        self.terminaler.iter().filter(|x| x.sesjon == t.sesjon && !self.stoppet.contains(&x.id)).collect()
    }

    /// Stopper alle terminalene i sesjonen. Avsluttet står som kort til det
    /// lukkes, og lukkes uten å spørre, for det er ingenting som kjører. Ellers
    /// spør nerdr først, og sier hva som kjører i de andre fanene.
    pub(crate) fn lukk_sesjon(&mut self, t: &Terminal) {
        let ider: Vec<String> = self.sesjonens_terminaler(t).iter().map(|x| x.id.clone()).collect();
        if matches!(self.agenter.get(&t.id), Some(Agent::Avsluttet { .. })) {
            for id in &ider {
                self.stopp(id);
            }
            return;
        }
        let mut programmer: Vec<&str> =
            self.sesjonens_terminaler(t).into_iter().filter(|x| x.id != t.id && x.kjører_program()).map(|x| x.fanenavn()).collect();
        programmer.dedup();
        let tittel = t.oppgave().map_or_else(|| self.sted(t), str::to_string);
        let hva = match programmer.is_empty() {
            true => format!("«{tittel}»."),
            false => format!("«{tittel}». Kjører også: {}.", programmer.join(", ")),
        };
        self.popup = Some(Popup::Spør(Spørsmål { spørsmål: "lukke sesjonen?", hva, ja: "lukk", svar: Ja::Stopp(ider) }));
    }

    /// Stopper terminalen fanen viser, med spørsmål først. Er det den siste i
    /// sesjonen, lukkes sesjonen og kortet med den.
    pub(crate) fn lukk_fane(&mut self, id: &str) {
        let Some(t) = self.terminaler.iter().find(|t| t.id == id).cloned() else { return };
        if t.avsluttet.is_some() {
            self.stopp(id);
        } else if self.sesjonens_terminaler(&t).len() <= 1 {
            self.lukk_sesjon(&t);
        } else {
            self.popup = Some(Popup::Spør(Spørsmål {
                spørsmål: "lukke fanen?",
                hva: format!("«{}» i {}.", t.fanenavn(), t.sesjon),
                ja: "lukk",
                svar: Ja::Stopp(vec![t.id]),
            }));
        }
    }

    /// Starter et skall i mappa til terminalen som vises, i samme sesjon.
    pub(crate) fn ny_terminal(&mut self) {
        let Some(t) = self.aktiv().cloned() else {
            self.beskjed = Some(("ingen sesjon å legge terminalen i".into(), Instant::now()));
            return;
        };
        let mut params = json!({
            "command": start::skallkommando(),
            "cwd": t.mappe,
            "labels": start::skalletiketter(&t.sesjon),
        });
        if let Some((cols, rows)) = self.start_størrelse() {
            params["cols"] = cols.into();
            params["rows"] = rows.into();
        }
        self.kall("terminal.start", params, Svar::NyFane);
    }

    pub(crate) fn bytt_fokus(&mut self, fokus: Fokus) {
        if fokus == self.fokus {
            return;
        }
        self.låst = match fokus {
            Fokus::Pane => self.valgt.as_ref().and_then(|t| Some((t.id.clone(), self.plass(t)?))),
            Fokus::Liste => {
                self.forlatt = self.låst.take();
                self.forlatt_siden = self.forlatt.as_ref().map(|_| Instant::now());
                None
            }
        };
        self.peker = self.valgt.as_ref().map(|t| t.id.clone());
        self.liste_følger = true;
        if fokus == Fokus::Liste {
            self.aktiv_pane.kopimodus = None;
        }
        // Det du har sett, er ledig, så det merkes først når du går ut. Ellers
        // ville den du går inn i, blitt ledig med en gang.
        if fokus == Fokus::Liste
            && let Some(id) = self.valgt.as_ref().map(|t| t.id.clone())
        {
            self.merk_sett(&id, nå_ms());
        }
        self.fokus = fokus;
    }
}
