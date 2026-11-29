//! Handlingene bak `:` og det som starter nye Claude-er.

use super::App;
use nerdr_kjerne::start;
use serde_json::json;
use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
use std::{env, thread};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use crate::{Fokus, Hendelse, Spørsmål, Svar, ny};
use crate::handlinger::{Handling, Handlinger};
use crate::popup::Popup;
use crate::utseende::Akse;

impl App {
    /// Starter Claude i en ny sesjon med navnet til mappa. Svaret kommer som en
    /// terminal, og nerdr går inn i den.
    pub(crate) fn start_claude(&mut self, mappe: PathBuf, samtale: Option<&str>) {
        let tatt: Vec<&str> = self.terminaler.iter().filter(|t| t.fra_nerdr).map(|t| t.sesjon.as_str()).collect();
        let sesjon = start::ledig_sesjonsnavn(&mappe, &tatt);
        let mut params = json!({
            "command": start::kommando(start::Valg { samtale, ..start::Valg::default() }),
            "cwd": mappe,
            "labels": start::etiketter(&sesjon),
        });
        if let Some((cols, rows)) = self.start_størrelse() {
            params["cols"] = cols.into();
            params["rows"] = rows.into();
        }
        self.kall("terminal.start", params, Svar::Startet);
    }

    pub(crate) fn velg_treff(&mut self) {
        match &self.popup {
            Some(Popup::Handlinger(_)) => self.kjør_valgt_handling(),
            Some(Popup::Velger(_)) => self.start_valgt(),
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
        let Some((mappe, samtale)) = v.valgt().map(|k| (k.mappe.clone(), k.samtale.clone())) else { return };
        self.popup = None;
        self.start_claude(mappe, samtale.as_deref());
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
            Handling::Prefiks(kode, ctrl) => {
                let m = if ctrl { KeyModifiers::CONTROL } else { KeyModifiers::NONE };
                self.prefikstast(KeyEvent::new(kode, m));
            }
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
        match start::chatmappe() {
            Ok(mappe) => {
                self.bytt_fokus(Fokus::Liste);
                self.start_claude(mappe, None);
            }
            Err(feil) => self.beskjed = Some((format!("fikk ikke laget mappa for chat: {feil}"), Instant::now())),
        }
    }

    /// Det tar sekunder å lese alle mappene i `$HOME`, så velgeren åpner med
    /// en gang og får mappene mens de leses. De leses på nytt hver gang, så en
    /// mappe du nettopp har laget, er med.
    pub(crate) fn åpne_velger(&mut self, fortsett: bool) {
        let kjører: HashSet<String> = self.agenter.values().filter_map(|a| a.claude()?.samtale.clone()).collect();
        let velger = ny::Velger::ny(fortsett, &self.konfig.join("projects"), &kjører);
        let (røtter, stopp, tx) = (velger.røtter(), velger.stopp(), self.tx.clone());
        let hjem = PathBuf::from(env::var("HOME").unwrap_or_default());
        thread::spawn(move || {
            ny::les_mapper(&røtter, &hjem, &stopp, |mapper, ferdig| {
                let _ = tx.send(Hendelse::Mapper(stopp.clone(), mapper, ferdig));
            });
        });
        self.popup = Some(Popup::Velger(velger));
    }
}
