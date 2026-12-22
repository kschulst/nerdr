//! Det kjernen melder, og hva det gjør med appen.

use super::App;
use nerdr_client::agent::{Agent, leftovers};
use nerdr_client::event::Event;
use nerdr_client::id::{SessionId, TerminalId};
use nerdr_client::repo::Repo;
use nerdr_client::terminal::{mark_named, mark_seen};
use nerdr_client::time::Timestamp;
use nerdr_core_protocol::ErrorKind;
use nerdr_core_protocol::rpc::RpcError;
use nerdr_core_protocol::screen::{ScreenParams, ScrollbackResult};
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::{ListResult, Terminal as KjerneTerminal};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Instant;
use crate::historikk::Historikk;
use crate::omverden::{Melding, Register};
use crate::popup::Popup;
use crate::{Fokus, Ja, Spørsmål, Svar};

fn les<T: DeserializeOwned>(verdi: Value) -> Option<T> {
    serde_json::from_value(verdi).ok()
}

impl App {
    pub(crate) fn kjerne(&mut self, melding: Melding) -> bool {
        match melding {
            Melding::Svar { id, svar } => self.svar(id, svar),
            Melding::Hendelse(hendelse) => self.hendelse(hendelse),
            Melding::Ugyldig => false,
            Melding::Lukket(grunn) => {
                self.ferdig = Some(grunn);
                false
            }
        }
    }

    fn svar(&mut self, id: u64, svar: Result<Value, RpcError>) -> bool {
        let Some(hva) = self.venter.remove(&id) else { return false };
        let verdi = match (svar, &hva) {
            (Ok(verdi), _) => verdi,
            (Err(feil), Svar::Limt { id, tekst }) if feil.data.kind == ErrorKind::UnsafePaste => {
                self.spør_om_innliming(id.clone(), tekst.clone());
                return true;
            }
            // Radene hentes igjen neste gang de trengs.
            (Err(_), Svar::Historikk { .. }) => return false,
            (Err(feil), Svar::NyttNavn) => {
                self.navnet_ble_ikke_tatt_imot(&feil);
                return true;
            }
            (Err(feil), Svar::Abonnert) => {
                self.ferdig = Some(format!("fikk ikke lista over terminaler: {}", feil.message));
                return false;
            }
            (Err(feil), _) => {
                self.beskjed(feil.message);
                return true;
            }
        };
        match hva {
            Svar::Abonnert => {
                let Some(liste) = les::<ListResult>(verdi) else { return false };
                self.roster.replace(&liste, &Register(&*self.ut));
                self.oppdater_lista();
                true
            }
            Svar::Startet => {
                let Some(startet) = les::<KjerneTerminal>(verdi) else { return false };
                self.gå_inn_i = Some(TerminalId::from(startet.id.as_str()));
                self.roster.insert(&startet, &Register(&*self.ut));
                self.oppdater_lista();
                true
            }
            Svar::NyFane => {
                let Some(startet) = les::<KjerneTerminal>(verdi) else { return false };
                let id = TerminalId::from(startet.id.as_str());
                self.roster.insert(&startet, &Register(&*self.ut));
                self.oppdater_lista();
                self.vis_fane(id);
                self.bytt_fokus(Fokus::Pane);
                true
            }
            Svar::NyttNavn => {
                let Some(sesjon) = les::<Session>(verdi) else { return false };
                if matches!(&self.popup, Some(Popup::Navn(n)) if n.sesjon == sesjon.id.as_str()) {
                    self.popup = None;
                }
                let id = SessionId::from(sesjon.id.as_str());
                let i_sesjonen: Vec<TerminalId> =
                    self.roster.terminals().iter().filter(|t| t.session == id).map(|t| t.id.clone()).collect();
                for t in &i_sesjonen {
                    self.kall("terminal.label", json!(mark_named(t)), Svar::Ingenting);
                }
                let hendelse = Event::Session { id, name: sesjon.name };
                self.roster.apply(&hendelse, &Register(&*self.ut));
                self.oppdater_lista();
                true
            }
            Svar::Historikk { id } => {
                let Some(rader) = les::<ScrollbackResult>(verdi) else { return false };
                if self.vist.as_ref() != Some(&id) {
                    return false;
                }
                self.aktiv_pane.historikk.ta_imot(rader);
                self.aktiv_pane.rull = self.aktiv_pane.rull.min(self.historie());
                // Kopimodus kan ha gått til en linje som viste seg å være droppet.
                let start = i64::try_from(self.aktiv_pane.historikk.start).unwrap_or(0);
                if let Some(modus) = &mut self.aktiv_pane.kopimodus {
                    modus.markør.0 = modus.markør.0.max(start);
                }
                true
            }
            Svar::Ingenting | Svar::Limt { .. } => false,
        }
    }

    fn spør_om_innliming(&mut self, id: TerminalId, tekst: String) {
        let første: String = tekst.lines().next().unwrap_or_default().chars().take(24).collect();
        self.popup = Some(Popup::Spør(Spørsmål {
            spørsmål: "lime inn?",
            hva: format!("«{første}» har flere linjer, og programmet har ikke bedt om bracketed paste. Linjeskiftene kan kjøre kommandoer."),
            ja: "lim inn",
            svar: Ja::LimInn { id, tekst },
        }));
    }

    fn hendelse(&mut self, hendelse: Event) -> bool {
        let hendelse = match hendelse {
            Event::Screen(skjerm) => return self.ny_skjerm(*skjerm),
            Event::Bell(_) | Event::Clipboard { .. } | Event::Other { .. } => return false,
            hendelse => hendelse,
        };
        match &hendelse {
            Event::Removed(id) => {
                let neste = self.fane_etter_fjerning(id);
                self.roster.apply(&hendelse, &Register(&*self.ut));
                // Kjernen har fjernet terminalen, så det er ingenting å koble fra.
                if self.festet.as_ref() == Some(id) {
                    self.festet = None;
                }
                self.stoppet.remove(id);
                if let Some(neste) = neste {
                    self.vis(neste);
                }
            }
            Event::Status { id, .. } => {
                self.roster.apply(&hendelse, &Register(&*self.ut));
                if self.forlatt.as_ref().is_some_and(|(forlatt, ..)| forlatt == id) {
                    self.forlatt = None;
                }
            }
            _ => {
                self.roster.apply(&hendelse, &Register(&*self.ut));
            }
        }
        self.oppdater_lista();
        true
    }

    /// En skjerm for en annen terminal enn den som vises, kan komme etter at
    /// nerdr har koblet fra den.
    fn ny_skjerm(&mut self, skjerm: ScreenParams) -> bool {
        if self.vist.as_ref().map(TerminalId::as_str) != Some(skjerm.id.as_str()) {
            return false;
        }
        let (top, bredde) = (self.aktiv_pane.skjerm.top, self.aktiv_pane.skjerm.cols);
        self.aktiv_pane.skjerm.apply(skjerm);
        self.hold_plassen(top, bredde);
        true
    }

    /// Radnumrene gjelder så lenge kjernen ikke nummererer om. Ny tekst skyver
    /// skjermen nedover i numrene, så en visning som er rullet opp, rulles like
    /// mye, og står på samme tekst.
    fn hold_plassen(&mut self, top: u64, bredde: u16) {
        let ny = &self.aktiv_pane.skjerm;
        // Ny bredde gir historikken nye rader og nye numre.
        if (bredde != 0 && ny.cols != bredde) || ny.top < top {
            self.aktiv_pane.historikk = Historikk::default();
            self.aktiv_pane.rull = 0;
            self.aktiv_pane.markering = None;
            self.aktiv_pane.kopimodus = None;
            return;
        }
        let økning = u32::try_from(ny.top - top).unwrap_or(u32::MAX);
        if økning > 0 {
            self.hent_markering();
        }
        if self.aktiv_pane.rull > 0 {
            self.rull_til(self.aktiv_pane.rull.saturating_add(økning));
        }
    }

    /// Regner ut lista, valget og det som hører til av det kjernen har sagt.
    pub(crate) fn oppdater_lista(&mut self) {
        let nå = (self.klokke)();
        let terminaler = self.roster.terminals();
        self.agenter = terminaler
            .iter()
            .filter_map(|t| {
                let agent = Agent::of(t, self.roster.registered(&t.id), self.stoppet.contains(&t.id), nå)?;
                Some((t.id.clone(), agent))
            })
            .collect();
        let rest = leftovers(terminaler, &self.agenter, &self.stoppet);
        self.agenter.extend(rest);
        self.agent_terminaler = terminaler.iter().filter(|t| self.agenter.contains_key(&t.id)).cloned().collect();
        self.rydd();
        self.husk_sett();
        self.repoer.retain(|id, _| self.agenter.contains_key(id));
        for t in &self.agent_terminaler {
            if let (false, Some(repo)) = (self.repoer.contains_key(&t.id), Repo::read(&t.folder)) {
                self.repoer.insert(t.id.clone(), repo);
            }
        }
        self.utenfor_kjernen = match self.agent_terminaler.is_empty() {
            true => {
                let pid: Vec<u32> = self.roster.terminals().iter().map(|t| t.claude_pid()).collect();
                self.ut.utenfor_kjernen(&pid)
            }
            false => 0,
        };

        if !self.valgt.as_ref().is_some_and(|id| self.agent_terminaler.iter().any(|t| &t.id == id)) {
            // Tastene du er midt i, skal ikke gå til en annen Claude.
            self.bytt_fokus(Fokus::Liste);
            match self.i_rekkefølge().first().cloned() {
                Some(t) => self.velg(t),
                None => {
                    self.valgt = None;
                    self.vis_ingen();
                }
            }
        }
        if !self.peker.as_ref().is_some_and(|id| self.agent_terminaler.iter().any(|t| &t.id == id)) {
            self.peker = self.valgt.clone();
        }
        let ny = self.gå_inn_i.as_ref().and_then(|id| self.agent_terminaler.iter().find(|t| &t.id == id));
        if let Some(t) = ny.cloned() {
            self.gå_inn_i = None;
            // Er du inne i en annen Claude, skal ikke tastene dine gå et annet
            // sted midt i en setning.
            if self.fokus == Fokus::Liste {
                self.velg(t);
                self.bytt_fokus(Fokus::Pane);
            }
        }
    }

    /// Kjernen sier ikke fra når tiden en som starter, har på seg, går ut.
    pub(crate) fn ferdig_med_å_starte(&self) -> bool {
        let nå = (self.klokke)();
        self.agenter.iter().any(|(id, a)| {
            matches!(a, Agent::Starting) && self.roster.terminals().iter().any(|t| &t.id == id && !t.is_starting(nå))
        })
    }

    /// Repoet og branchen kan endre seg uten at kjernen sier fra.
    pub(crate) fn les_repoer(&mut self) {
        self.repoer = self.agent_terminaler.iter().filter_map(|t| Some((t.id.clone(), Repo::read(&t.folder)?))).collect();
        self.repoer_lest = Instant::now();
    }

    /// Kalles også på tid, for en sesjon med bare skall ryddes først når den har
    /// stått slik i `BARE_SKALL_LENGE`, og kjernen sier ikke fra da. Sier om noe
    /// ble stoppet.
    pub(crate) fn rydd(&mut self) -> bool {
        self.rydd_ved(Instant::now())
    }

    pub(crate) fn rydd_ved(&mut self, nå: Instant) -> bool {
        let ider = self.rydding.to_stop(self.roster.terminals(), &self.stoppet, nå);
        for id in &ider {
            self.stopp(id);
        }
        !ider.is_empty()
    }

    pub(crate) fn stopp(&mut self, id: &TerminalId) {
        if self.stoppet.insert(id.clone()) {
            self.kall("terminal.stop", json!({ "id": id }), Svar::Ingenting);
        }
    }

    /// Tar inn det kjernen har for terminalene der en Claude kjører. En Claude
    /// ingen nerdr har sett før, får tiden nå, også som etikett, så det den
    /// blir ferdig med mens nerdr er lukket, venter på deg neste gang.
    pub(crate) fn husk_sett(&mut self) {
        self.sett.retain(|id, _| self.agenter.get(id).and_then(Agent::claude).is_some());
        let nå = Timestamp::now();
        for t in self.agent_terminaler.clone() {
            if self.agenter.get(&t.id).and_then(Agent::claude).is_none() {
                continue;
            }
            match (self.sett.get(&t.id).copied(), t.labels.seen) {
                (None, None) => self.merk_sett(&t.id, nå),
                (her, i_kjernen) => {
                    self.sett.insert(t.id.clone(), her.max(i_kjernen).unwrap_or(nå));
                }
            }
        }
    }

    pub(crate) fn merk_sett(&mut self, id: &TerminalId, tid: Timestamp) {
        self.sett.insert(id.clone(), tid);
        if self.roster.get(id).is_some() {
            self.kall("terminal.label", json!(mark_seen(id, tid)), Svar::Ingenting);
        }
    }
}
