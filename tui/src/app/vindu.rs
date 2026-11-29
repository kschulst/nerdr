//! Terminalen som vises, fanene i sesjonen og fokuset.

use super::App;
use nerdr_kjerne::terminaler::Terminal;
use serde_json::json;
use std::time::Instant;
use crate::{AktivPane, Fokus, Lukke, Svar, bokser, nå_ms};
use crate::agent::Agent;
use crate::bokser::Boks;
use crate::popup::Popup;

impl App {
    /// Neste eller forrige Claude i lista. Fra panen går du inn i den.
    pub(crate) fn bla(&mut self, steg: isize) {
        let inne = self.fokus == Fokus::Pane;
        // Via lista, så panen du forlater, merkes som sett.
        self.bytt_fokus(Fokus::Liste);
        let fra = self.valgt.as_ref().map(|t| t.id.clone());
        if let Some(neste) = self.nabo(fra.as_deref(), steg) {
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

    /// Kobler nerdr fra terminalen som vises og til `id`, som observatør. Det
    /// er kjernen som sender skjermen.
    pub(crate) fn vis(&mut self, id: String) {
        if self.vist.as_ref() == Some(&id) {
            return;
        }
        self.frakoble();
        self.forrige_vindu = self.vist.replace(id.clone()).filter(|forrige| self.rå.iter().any(|t| &t.id == forrige));
        // En terminal som er avsluttet, har ingen skjerm å vise.
        if self.rå.iter().any(|t| t.id == id && t.exit.is_none()) {
            self.kall("terminal.attach", json!({ "id": id, "role": "observe" }), Svar::Ingenting);
        }
        self.nullstill_aktiv();
    }

    /// Når ingen terminal skal vises.
    pub(crate) fn vis_ingen(&mut self) {
        self.frakoble();
        self.vist = None;
        self.nullstill_aktiv();
    }

    fn frakoble(&mut self) {
        let Some(forrige) = self.vist.clone() else { return };
        if self.rå.iter().any(|t| t.id == forrige && t.exit.is_none()) {
            self.kall("terminal.detach", json!({ "id": forrige }), Svar::Ingenting);
        }
        self.skjerm_fra_kjernen = Default::default();
        self.bilde.clear();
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

    /// Avsluttet står som kort til det lukkes, og lukkes uten å spørre, for
    /// det er ingenting som kjører. Ellers spør nerdr først.
    pub(crate) fn lukk_sesjon(&mut self, t: &Terminal) {
        if matches!(self.agenter.get(&t.id), Some(Agent::Avsluttet { .. })) {
            self.stopp(&t.id);
            return;
        }
        let tittel = t.oppgave().map_or_else(|| self.sted(t), str::to_string);
        self.popup = Some(Popup::Lukke(Lukke { spørsmål: "lukke sesjonen?", hva: format!("«{tittel}»."), terminaler: vec![t.id.clone()] }));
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
