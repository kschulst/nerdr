//! Handlingene bak `:` og det som starter nye Claude-er.

use super::App;
use nerdr_core_protocol::ErrorKind;
use nerdr_core_protocol::rpc::RpcError;
use nerdr_core_protocol::terminal::StartParams;
use nerdr_client::id::ConversationId;
use nerdr_client::launch::{self, ChatFolderError, Launch};
use nerdr_client::search::Roots;
use serde_json::json;
use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
use std::collections::HashSet;
use std::path::PathBuf;
use crate::{Fokus, Hendelse, Spørsmål, Svar};
use crate::handlinger::{Handling, Handlinger};
use crate::popup::{Navnefelt, Popup};
use crate::sokefelt::Søkefelt;
use crate::velger::Velger;
use crate::utseende::Akse;

impl App {
    /// Starter Claude i en ny sesjon med navnet til mappa. Svaret kommer som en
    /// terminal, og nerdr går inn i den.
    pub(crate) fn start_claude(&mut self, mappe: PathBuf, samtale: Option<&str>) {
        let samtale = samtale.and_then(ConversationId::parse);
        self.start(launch::claude(&mappe, Launch { conversation: samtale.as_ref(), ..Launch::default() }), Svar::Startet);
    }

    pub(crate) fn start(&mut self, mut params: StartParams, svar: Svar) {
        if let Some((cols, rows)) = self.start_størrelse() {
            params.cols = Some(cols);
            params.rows = Some(rows);
        }
        self.kall("terminal.start", json!(params), svar);
    }

    /// Feltet for nytt navn på sesjonen du er inne i, eller på kortet pekeren
    /// står på.
    pub(crate) fn åpne_nytt_navn(&mut self) {
        let id = match self.fokus {
            Fokus::Pane => self.vist.clone(),
            Fokus::Liste => self.peker.clone(),
        };
        let Some(t) = id.and_then(|id| self.roster.get(&id)).cloned() else {
            self.beskjed("ingen sesjon å gi nytt navn".into());
            return;
        };
        let mut felt = Søkefelt::default();
        felt.skriv(&t.session_name);
        self.popup = Some(Popup::Navn(Navnefelt { sesjon: t.session, felt, feil: None }));
    }

    /// Feltet står åpent til kjernen har svart, så et navn som er tatt, kan
    /// rettes.
    pub(crate) fn gi_nytt_navn(&mut self) {
        let Some(Popup::Navn(n)) = &mut self.popup else { return };
        let navn = n.felt.søk.trim().to_string();
        if navn.is_empty() {
            n.feil = Some("navnet kan ikke være tomt".into());
            return;
        }
        let params = json!({ "id": n.sesjon.as_str(), "name": navn });
        self.kall("session.rename", params, Svar::NyttNavn);
    }

    pub(crate) fn navnet_ble_ikke_tatt_imot(&mut self, feil: &RpcError) {
        let Some(Popup::Navn(n)) = &mut self.popup else {
            self.beskjed(format!("fikk ikke gitt sesjonen nytt navn: {}", feil.message));
            return;
        };
        n.feil = Some(match feil.data.kind {
            ErrorKind::NameTaken => format!("en annen sesjon heter «{}»", n.felt.søk.trim()),
            _ => format!("kjernen tok ikke imot navnet: {}", feil.message),
        });
    }

    pub(crate) fn velg_treff(&mut self) {
        match &self.popup {
            Some(Popup::Handlinger(_)) => self.kjør_valgt_handling(),
            Some(Popup::Velger(_)) => self.start_valgt(),
            Some(Popup::Navn(_)) => self.gi_nytt_navn(),
            _ => {}
        }
    }

    pub(crate) fn kjør_valgt_handling(&mut self) {
        let Some(Popup::Handlinger(h)) = self.popup.take() else { return };
        if let Some(handling) = h.valgt() {
            self.kjør(handling);
        }
    }

    /// Uten treff står velgeren åpen, så du kan søke på nytt.
    pub(crate) fn start_valgt(&mut self) {
        let Some(Popup::Velger(v)) = &self.popup else { return };
        let Some((mappe, samtale)) = v.valgt().map(|k| (k.folder.clone(), k.conversation.clone())) else { return };
        self.popup = None;
        self.start_claude(mappe, samtale.as_ref().map(ConversationId::as_str));
    }

    pub(crate) fn spørsmål(&self) -> Option<&Spørsmål> {
        match &self.popup {
            Some(Popup::Spør(s)) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn åpne_handlinger(&mut self) {
        self.popup = Some(Popup::Handlinger(Handlinger::ny(&self.prefiks.navn(), &self.utseende)));
    }

    pub(crate) fn kjør(&mut self, handling: Handling) {
        match handling {
            Handling::Prefiks(kode) => self.prefikstast(KeyEvent::new(kode, KeyModifiers::NONE)),
            Handling::Utseende(akse, i) => {
                self.utseende.sett(akse, i);
                self.lagre_utseende(akse);
            }
        }
    }

    /// Bredden overstyrer den du har dratt til.
    pub(crate) fn lagre_utseende(&mut self, akse: Akse) {
        if akse == Akse::Bredde {
            self.liste_bredde = self.utseende.bredde.kolonner();
            self.liste_stripe = false;
        }
        self.lagre_innstillinger();
    }

    /// Det som starter en Claude, går via lista, så du går inn i den nye selv
    /// om du startet den fra en pane.
    pub(crate) fn ny_sesjon(&mut self, fortsett: bool) {
        self.bytt_fokus(Fokus::Liste);
        self.åpne_velger(fortsett);
    }

    pub(crate) fn ny_chat(&mut self) {
        match launch::chat_folder() {
            Ok(mappe) => {
                self.bytt_fokus(Fokus::Liste);
                self.start_claude(mappe, None);
            }
            Err(feil) => {
                let grunn = match feil {
                    ChatFolderError::HomeNotFound => "fant ikke hjemmemappa".to_string(),
                    ChatFolderError::Io(feil) => feil.to_string(),
                };
                self.beskjed(format!("fikk ikke laget mappa for chat: {grunn}"))
            }
        }
    }

    /// Det tar sekunder å lese alle mappene i `$HOME`, så velgeren åpner med
    /// en gang og får mappene mens de leses. De leses på nytt hver gang, så en
    /// mappe du nettopp har laget, er med.
    pub(crate) fn åpne_velger(&mut self, fortsett: bool) {
        let kjører: HashSet<ConversationId> = self.agenter.values().filter_map(|a| a.claude()?.conversation.clone()).collect();
        let velger = Velger::ny(fortsett, self.claude_code.clone(), kjører, Roots::from_env());
        let (stopp, tx) = (velger.stopp(), self.tx.clone());
        velger.les_i_bakgrunnen(move |funn| {
            let _ = tx.send(Hendelse::Velger(stopp.clone(), funn));
        });
        self.popup = Some(Popup::Velger(velger));
    }
}
