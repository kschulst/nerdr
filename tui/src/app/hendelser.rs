//! Det kjernen melder, og hva det gjør med appen.

use super::App;
use nerdr_core_protocol::events::{CwdEvent, ExitedEvent, ForegroundEvent, LabelsEvent, SizeEvent, StatusEvent, TitleEvent};
use nerdr_core_protocol::ErrorKind;
use nerdr_core_protocol::rpc::{Notification, RpcError};
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::screen::{ScreenParams, ScrollbackResult};
use nerdr_core_protocol::terminal::{IdParams, ListResult, Terminal as KjerneTerminal};
use nerdr_kjerne::kobling::Melding;
use nerdr_kjerne::terminaler::{self, SETT};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Instant;
use crate::agent::{self, Agent};
use crate::historikk::Historikk;
use crate::popup::Popup;
use crate::{Fokus, Ja, Spørsmål, Svar, nå_ms, rydd};

fn les<T: DeserializeOwned>(verdi: Value) -> Option<T> {
    serde_json::from_value(verdi).ok()
}

impl App {
    pub(crate) fn kjerne(&mut self, melding: Melding) -> bool {
        match melding {
            Melding::Svar { id, svar } => self.svar(id, svar),
            Melding::Varsel(varsel) => self.varsel(varsel),
            Melding::Ugyldig(_) => false,
            Melding::Lukket(grunn) => {
                self.ferdig = Some(grunn);
                false
            }
        }
    }

    fn svar(&mut self, id: u64, svar: Result<Value, RpcError>) -> bool {
        let Some(hva) = self.venter.remove(&id) else { return false };
        let verdi = match svar {
            Ok(verdi) => verdi,
            Err(feil) if feil.data.kind == ErrorKind::UnsafePaste && matches!(hva, Svar::Limt { .. }) => {
                if let Svar::Limt { id, tekst } = hva {
                    self.spør_om_innliming(id, tekst);
                }
                return true;
            }
            // Radene hentes igjen neste gang de trengs.
            Err(_) if matches!(hva, Svar::Historikk { .. }) => return false,
            Err(feil) if matches!(hva, Svar::NyttNavn) => {
                self.navnet_ble_ikke_tatt_imot(&feil);
                return true;
            }
            Err(feil) if matches!(hva, Svar::Abonnert) => {
                self.ferdig = Some(format!("fikk ikke lista over terminaler: {}", feil.message));
                return false;
            }
            Err(feil) => {
                self.beskjed = Some((feil.message, Instant::now()));
                return true;
            }
        };
        match hva {
            Svar::Abonnert => {
                let Some(liste) = les::<ListResult>(verdi) else { return false };
                self.rå = liste.terminals;
                self.sesjoner = liste.sessions;
                self.rå.sort_by_key(|t| terminaler::nummer(&t.id));
                for id in self.rå.iter().map(|t| t.id.clone()).collect::<Vec<_>>() {
                    self.slå_opp_samtale(&id);
                }
                self.oppdater_lista();
                true
            }
            Svar::Startet => {
                let Some(startet) = les::<KjerneTerminal>(verdi) else { return false };
                self.gå_inn_i = Some(startet.id.clone());
                self.sett_inn(startet);
                self.oppdater_lista();
                true
            }
            Svar::NyFane => {
                let Some(startet) = les::<KjerneTerminal>(verdi) else { return false };
                let id = startet.id.clone();
                self.sett_inn(startet);
                self.oppdater_lista();
                self.vis_vindu(id);
                self.bytt_fokus(Fokus::Pane);
                true
            }
            Svar::NyttNavn => {
                let Some(sesjon) = les::<Session>(verdi) else { return false };
                if matches!(&self.popup, Some(Popup::Navn(n)) if n.sesjon == sesjon.id) {
                    self.popup = None;
                }
                self.ny_sesjon_fra_kjernen(sesjon);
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

    fn spør_om_innliming(&mut self, id: String, tekst: String) {
        let første: String = tekst.lines().next().unwrap_or_default().chars().take(24).collect();
        self.popup = Some(Popup::Spør(Spørsmål {
            spørsmål: "lime inn?",
            hva: format!("«{første}» har flere linjer, og programmet har ikke bedt om bracketed paste. Linjeskiftene kan kjøre kommandoer."),
            ja: "lim inn",
            svar: Ja::LimInn { id, tekst },
        }));
    }

    /// `events.started` kan komme før svaret på `terminal.start`, og da er
    /// terminalen her fra før.
    fn sett_inn(&mut self, ny: KjerneTerminal) {
        let id = ny.id.clone();
        match self.rå.iter_mut().find(|t| t.id == id) {
            Some(gammel) => *gammel = ny,
            None => {
                self.rå.push(ny);
                self.rå.sort_by_key(|t| terminaler::nummer(&t.id));
            }
        }
        self.slå_opp_samtale(&id);
    }

    fn varsel(&mut self, varsel: Notification) -> bool {
        let Notification { method, params, .. } = varsel;
        match method.as_str() {
            "terminal.screen" => return les::<ScreenParams>(params).is_some_and(|p| self.ny_skjerm(p)),
            "events.started" => {
                let Some(t) = les::<KjerneTerminal>(params) else { return false };
                self.sett_inn(t);
            }
            "events.session" => {
                let Some(sesjon) = les::<Session>(params) else { return false };
                self.ny_sesjon_fra_kjernen(sesjon);
            }
            "events.session_removed" => {
                let Some(e) = les::<IdParams>(params) else { return false };
                self.sesjoner.retain(|s| s.id != e.id);
            }
            "events.exited" => {
                let Some(e) = les::<ExitedEvent>(params) else { return false };
                self.endre(&e.id, |t| t.exit = Some(e.exit.clone()));
            }
            "events.removed" => {
                let Some(e) = les::<IdParams>(params) else { return false };
                let neste = self.fane_etter_fjerning(&e.id);
                self.rå.retain(|t| t.id != e.id);
                // Kjernen har fjernet terminalen, så det er ingenting å koble fra.
                if self.festet.as_ref() == Some(&e.id) {
                    self.festet = None;
                }
                self.stoppet.remove(&e.id);
                self.samtaler.remove(&e.id);
                if let Some(neste) = neste {
                    self.vis(neste);
                }
            }
            "events.title" => {
                let Some(e) = les::<TitleEvent>(params) else { return false };
                self.endre(&e.id, |t| t.title = e.title.clone());
            }
            "events.cwd" => {
                let Some(e) = les::<CwdEvent>(params) else { return false };
                self.endre(&e.id, |t| t.cwd = e.cwd.clone());
            }
            "events.foreground" => {
                let Some(e) = les::<ForegroundEvent>(params) else { return false };
                self.endre(&e.id, |t| t.foreground = Some(e.foreground.clone()));
                // Claude Code skriver registerfila på sin egen pid, så samtalen
                // finnes først når Claude er i forgrunnen.
                self.slå_opp_samtale(&e.id);
            }
            "events.status" => {
                let Some(e) = les::<StatusEvent>(params) else { return false };
                self.endre(&e.id, |t| t.status = e.status.clone());
                if self.forlatt.as_ref().is_some_and(|(id, _)| *id == e.id) {
                    self.forlatt = None;
                }
                if !self.samtaler.contains_key(&e.id) {
                    self.slå_opp_samtale(&e.id);
                }
            }
            "events.labels" => {
                let Some(e) = les::<LabelsEvent>(params) else { return false };
                self.endre(&e.id, |t| t.labels = e.labels.clone());
            }
            "events.size" => {
                let Some(e) = les::<SizeEvent>(params) else { return false };
                self.endre(&e.id, |t| (t.cols, t.rows) = (e.cols, e.rows));
            }
            _ => return false,
        }
        self.oppdater_lista();
        true
    }

    fn ny_sesjon_fra_kjernen(&mut self, sesjon: Session) {
        match self.sesjoner.iter_mut().find(|s| s.id == sesjon.id) {
            Some(gammel) => *gammel = sesjon,
            None => self.sesjoner.push(sesjon),
        }
    }

    fn endre(&mut self, id: &str, endring: impl FnOnce(&mut KjerneTerminal)) {
        if let Some(t) = self.rå.iter_mut().find(|t| t.id == id) {
            endring(t);
        }
    }

    /// En skjerm for en annen terminal enn den som vises, kan komme etter at
    /// nerdr har koblet fra den.
    fn ny_skjerm(&mut self, skjerm: ScreenParams) -> bool {
        if self.vist.as_ref() != Some(&skjerm.id) {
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

    fn slå_opp_samtale(&mut self, id: &str) {
        let Some(t) = self.rå.iter().find(|t| t.id == id).map(|t| terminaler::fra_kjernen(t, &self.sesjoner)) else { return };
        match self.ut.samtale(t.pid) {
            Some(samtale) => self.samtaler.insert(id.to_string(), samtale),
            None => self.samtaler.remove(id),
        };
    }

    /// Regner ut lista, valget og det som hører til av det kjernen har sagt.
    pub(crate) fn oppdater_lista(&mut self) {
        self.terminaler = self.rå.iter().map(|t| terminaler::fra_kjernen(t, &self.sesjoner)).collect();
        self.agenter = self
            .terminaler
            .iter()
            .filter_map(|t| Some((t.id.clone(), agent::agent(t, self.samtaler.get(&t.id), self.stoppet.contains(&t.id))?)))
            .collect();
        let rest = agent::rest(&self.terminaler, &self.agenter, &self.stoppet);
        self.agenter.extend(rest);
        self.agent_terminaler = self.terminaler.iter().filter(|t| self.agenter.contains_key(&t.id)).cloned().collect();
        self.rydd();
        self.husk_sett();
        self.repoer.retain(|id, _| self.agenter.contains_key(id));
        for (id, agent) in &self.agenter {
            if let (false, Some(repo)) = (self.repoer.contains_key(id), nerdr_kjerne::git::les(agent.mappe())) {
                self.repoer.insert(id.clone(), repo);
            }
        }
        self.utenfor_kjernen = match self.agent_terminaler.is_empty() {
            true => {
                let pid: Vec<u32> = self.terminaler.iter().map(|t| t.pid).collect();
                self.ut.utenfor_kjernen(&pid)
            }
            false => 0,
        };

        let valgt = self.valgt.as_ref().and_then(|v| self.agent_terminaler.iter().find(|t| t.id == v.id));
        match valgt.cloned() {
            Some(t) => self.valgt = Some(t),
            None => {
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
        }
        if !self.peker.as_ref().is_some_and(|id| self.agent_terminaler.iter().any(|t| &t.id == id)) {
            self.peker = self.valgt.as_ref().map(|t| t.id.clone());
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
        self.agenter.iter().any(|(id, a)| {
            matches!(a, Agent::Starter { .. }) && self.terminaler.iter().any(|t| &t.id == id && !t.starter())
        })
    }

    /// Repoet og branchen kan endre seg uten at kjernen sier fra.
    pub(crate) fn les_repoer(&mut self) {
        self.repoer = self.agenter.iter().filter_map(|(id, a)| Some((id.clone(), nerdr_kjerne::git::les(a.mappe())?))).collect();
        self.repoer_lest = Instant::now();
    }

    /// Terminalene nerdr har startet, der Claude avsluttet uten feil, har ikke
    /// mer å vise.
    fn rydd(&mut self) {
        let ferdige: Vec<String> = self
            .terminaler
            .iter()
            .filter(|t| t.fra_nerdr && t.avsluttet.as_ref().is_some_and(|e| e.code == Some(0)))
            .map(|t| t.id.clone())
            .filter(|id| !self.stoppet.contains(id))
            .collect();
        for id in ferdige {
            self.stopp(&id);
        }
        self.rydd_skall();
    }

    /// Stopper sesjonene som har stått med bare skall en stund. Sier om noe ble stoppet.
    pub(crate) fn rydd_skall(&mut self) -> bool {
        let ider = rydd::ryddes(&self.terminaler, &self.stoppet, &mut self.bare_skall_siden, Instant::now());
        for id in &ider {
            self.stopp(id);
        }
        !ider.is_empty()
    }

    pub(crate) fn stopp(&mut self, id: &str) {
        if self.stoppet.insert(id.to_string()) {
            self.kall("terminal.stop", json!({ "id": id }), Svar::Ingenting);
        }
    }

    /// Tar inn det kjernen har for terminalene der en Claude kjører. En Claude
    /// ingen nerdr har sett før, får tiden nå, også som etikett, så det den
    /// blir ferdig med mens nerdr er lukket, venter på deg neste gang.
    pub(crate) fn husk_sett(&mut self) {
        self.sett.retain(|id, _| self.agenter.get(id).and_then(Agent::claude).is_some());
        let nå = nå_ms();
        for t in self.agent_terminaler.clone() {
            if self.agenter.get(&t.id).and_then(Agent::claude).is_none() {
                continue;
            }
            match (self.sett.get(&t.id).copied(), t.sett) {
                (None, None) => self.merk_sett(&t.id, nå),
                (her, i_kjernen) => {
                    self.sett.insert(t.id.clone(), her.max(i_kjernen).unwrap_or(nå));
                }
            }
        }
    }

    pub(crate) fn merk_sett(&mut self, id: &str, tid: u64) {
        self.sett.insert(id.to_string(), tid);
        if self.rå.iter().any(|t| t.id == id) {
            self.kall("terminal.label", json!({ "id": id, "set": { SETT: tid.to_string() } }), Svar::Ingenting);
        }
    }
}
