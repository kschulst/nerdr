//! Tilstanden til nerdr og hendelsesløkka.

use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::Terminal as KjerneTerminal;
use nerdr_kjerne::register::Samtale;
use nerdr_kjerne::terminaler::Terminal;
use nerdr_kjerne::{git, konfigkatalog};
use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::execute;
use ratatui::crossterm::event::{Event, KeyEventKind};
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use ratatui::layout::{Rect, Size};
use serde_json::{Value, json};
use std::io;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use crate::{AktivPane, innstillinger, Fokus, Hendelse, Svar, bokser, tegn};
use crate::agent::Agent;
use crate::grupper::Plassering;
use crate::omverden::Omverden;
use crate::popup::Popup;
use crate::tegn::Mål;
use crate::utseende::Utseende;

/// Tiden nerdr venter på noe nytt før det tegnes på nytt, så tidene på kortene
/// og beskjedene som skal bort, følger klokka.
const TIKK: Duration = Duration::from_millis(500);
const KOPIERT_VISES: Duration = Duration::from_millis(1500);
const BESKJED_VISES: Duration = Duration::from_secs(4);
const REPOER_INTERVALL: Duration = Duration::from_secs(2);
/// Så lenge kortet du gikk ut av, holder plassen sin uten at kjernen har meldt
/// noe nytt. Claude melder `working` litt etter at du har sendt prompten.
const FORLATT_MAKS: Duration = Duration::from_secs(2);

mod hendelser;
mod vindu;
mod tast;
mod mus;
mod liste;
mod handling;

pub(crate) struct App {
    pub(crate) ut: Box<dyn Omverden>,
    /// For det som leses i egne tråder.
    pub(crate) tx: Sender<Hendelse>,
    /// Hva svaret på et kall gjelder, etter id-en kallet fikk.
    pub(crate) venter: HashMap<u64, Svar>,

    /// Terminalene i kjernen slik kjernen sender dem. `terminaler` regnes ut
    /// av dem, så hendelsene bare endrer det kjernen har sagt.
    pub(crate) rå: Vec<KjerneTerminal>,
    /// Sesjonene i kjernen, med navnene.
    pub(crate) sesjoner: Vec<Session>,
    /// Alle terminalene, etter når de ble laget.
    pub(crate) terminaler: Vec<Terminal>,
    /// Terminalene som har et kort i lista.
    pub(crate) agent_terminaler: Vec<Terminal>,
    /// Terminal-id → det kortet i lista står for.
    pub(crate) agenter: HashMap<String, Agent>,
    /// Terminal-id → samtalen registeret har for Claude-en.
    pub(crate) samtaler: HashMap<String, Samtale>,
    /// Terminaler nerdr har bedt kjernen fjerne.
    pub(crate) stoppet: HashSet<String>,
    /// Konfigurasjonskatalogen til Claude Code, med samtalene i `projects`.
    pub(crate) konfig: PathBuf,
    /// Lest bare når lista er tom, for det er da du lurer på hvor de er.
    pub(crate) utenfor_kjernen: usize,
    /// Terminal-id → repoet og branchen mappa til Claude-en står i.
    pub(crate) repoer: HashMap<String, git::Repo>,
    /// Terminal-id → da du sist var inne i terminalen, også skrevet som etikett.
    /// En Claude nerdr ikke har sett før, regnes som sett, så ingenting havner
    /// i «venter på deg» første gang nerdr starter.
    pub(crate) sett: HashMap<String, u64>,
    /// Terminalen du er inne i, og plassen den hadde da du gikk inn. Den blir
    /// stående der i delen til du går ut, så kortet ikke flytter seg for hver
    /// melding.
    pub(crate) låst: Option<(String, Plassering)>,
    /// Terminalen du sist gikk ut av, med plassen fra `låst`. Den holdes til
    /// neste endring fra kjernen, fordi tilstanden nerdr har, kan være eldre
    /// enn prompten du nettopp sendte.
    pub(crate) forlatt: Option<(String, Plassering)>,
    /// Da repoene og branchene sist ble lest. Kjernen sier ikke fra når en
    /// branch byttes.
    pub(crate) repoer_lest: Instant,
    /// Da `forlatt` ble satt.
    pub(crate) forlatt_siden: Option<Instant>,
    /// Da en sesjon nerdr har startet, ble stående med bare skall.
    pub(crate) bare_skall_siden: HashMap<String, Instant>,
    /// Prosjektene som er brettet sammen, når lista er ordnet etter mappe.
    pub(crate) brettet: HashSet<String>,

    /// Claude-en som er valgt i lista, og som vises til høyre.
    pub(crate) valgt: Option<Terminal>,
    /// Id-en til kortet piltastene står på i lista. Den byttes til først med
    /// `⏎`, så du kan bla forbi andre uten å bytte Claude.
    pub(crate) peker: Option<String>,
    /// Bredden på lista med skillelinja, når den ikke er en stripe.
    pub(crate) liste_bredde: u16,
    /// Lista er en stripe med bare tegnene.
    pub(crate) liste_stripe: bool,
    /// Fila med bredden og utseendet. Ingen sti, ingen lagring.
    innstillinger_sti: Option<PathBuf>,
    pub(crate) drar_skille: bool,
    /// Første rad i lista som vises, når den ikke får plass.
    pub(crate) liste_rull: u16,
    /// Lista ruller så den valgte vises, til du ruller den selv.
    pub(crate) liste_følger: bool,
    /// Terminalen som vises til høyre, og som nerdr er koblet til.
    pub(crate) vist: Option<String>,
    pub(crate) forrige_vindu: Option<String>,
    /// Terminalen nerdr er koblet til som `control`. Er det en annen enn
    /// `vist`, er `terminal.detach` på vei.
    pub(crate) festet: Option<String>,
    /// Terminalen og størrelsen nerdr sist ba om, så en tegning med samme boks
    /// ikke gir et nytt kall.
    pub(crate) sendt_størrelse: Option<(String, (u16, u16))>,
    /// Formen på markøren nerdr sist ba terminalen om.
    pub(crate) markørform: SetCursorStyle,
    /// Vertsterminalen har fokus. Terminalen som vises, har det da også, og
    /// det er det som gir nerdr ledelsen over størrelsen.
    pub(crate) vert_fokus: bool,
    /// Tilstanden til terminalen som vises.
    pub(crate) aktiv_pane: AktivPane,

    pub(crate) fokus: Fokus,
    pub(crate) prefiks: crate::taster::Prefiks,
    pub(crate) utseende: Utseende,
    /// Hjelp, innstillinger, spørsmål, handlinger eller mappevelger.
    pub(crate) popup: Option<Popup>,
    /// Prefikset er trykket, og neste tast er en kommando.
    pub(crate) etter_prefiks: bool,
    pub(crate) visning: Rect,
    pub(crate) skjerm: Rect,
    /// Kolonne og rad, til terminalen mister fokus. Terminalen sier ikke fra
    /// når musen forlater vinduet.
    pub(crate) musen: Option<(u16, u16)>,
    /// Det som sist ble klikket på, og når, så et klikk til er et dobbeltklikk.
    pub(crate) sist_klikket: Option<(Mål, Instant)>,
    /// Det forrige klikket gikk ikke til panen, og det gjør ikke slippet heller.
    pub(crate) svelg_slipp: bool,
    /// Da markeringen sist ble kopiert, så det kan stå en liten stund.
    pub(crate) kopiert: Option<Instant>,
    /// Det nerdr ikke kunne gjøre, og når det skjedde.
    pub(crate) beskjed: Option<(String, Instant)>,
    /// Terminalen nerdr skal gå inn i når den dukker opp.
    pub(crate) gå_inn_i: Option<String>,
    pub(crate) ferdig: Option<String>,
}

impl App {
    pub(crate) fn ny(ut: Box<dyn Omverden>, tx: Sender<Hendelse>) -> App {
        App {
            ut,
            tx,
            venter: HashMap::new(),
            rå: Vec::new(),
            sesjoner: Vec::new(),
            terminaler: Vec::new(),
            agent_terminaler: Vec::new(),
            agenter: HashMap::new(),
            samtaler: HashMap::new(),
            stoppet: HashSet::new(),
            konfig: konfigkatalog(),
            utenfor_kjernen: 0,
            repoer: HashMap::new(),
            sett: HashMap::new(),
            låst: None,
            forlatt: None,
            repoer_lest: Instant::now(),
            forlatt_siden: None,
            bare_skall_siden: HashMap::new(),
            brettet: HashSet::new(),
            valgt: None,
            peker: None,
            liste_bredde: tegn::LISTE,
            liste_stripe: false,
            innstillinger_sti: None,
            drar_skille: false,
            liste_rull: 0,
            liste_følger: true,
            vist: None,
            forrige_vindu: None,
            festet: None,
            sendt_størrelse: None,
            markørform: SetCursorStyle::DefaultUserShape,
            vert_fokus: true,
            aktiv_pane: AktivPane::default(),
            fokus: Fokus::Liste,
            prefiks: crate::taster::Prefiks::fra_miljø().unwrap_or_default(),
            utseende: Utseende::ny(bokser::Rammer::Linjer),
            popup: None,
            etter_prefiks: false,
            visning: Rect::default(),
            skjerm: Rect::default(),
            musen: None,
            sist_klikket: None,
            svelg_slipp: false,
            kopiert: None,
            beskjed: None,
            gå_inn_i: None,
            ferdig: None,
        }
    }

    /// `innstillinger_sti` settes her og ikke i `ny`, så testene aldri leser
    /// eller skriver brukerens fil.
    fn last_innstillinger(&mut self) {
        self.innstillinger_sti = innstillinger::sti();
        let Some(sti) = &self.innstillinger_sti else { return };
        let lest = innstillinger::hent(sti);
        if let Some((bredde, stripe)) = lest.liste {
            self.liste_bredde = bredde.max(tegn::LISTE_MIN);
            self.liste_stripe = stripe;
        }
        if let Some(tekst) = lest.utseende {
            self.utseende.les(&tekst);
        }
    }

    pub(crate) fn lagre_innstillinger(&mut self) {
        let Some(sti) = &self.innstillinger_sti else { return };
        let innstillinger = innstillinger::Innstillinger {
            liste: Some((self.liste_bredde, self.liste_stripe)),
            utseende: Some(self.utseende.tekst()),
        };
        if innstillinger::lagre(sti, &innstillinger).is_err() {
            self.beskjed = Some(("Fikk ikke lagret innstillingene".into(), Instant::now()));
        }
    }

    /// Kjernen får fargene til terminalen før noe starter, så en Claude med
    /// temaet «auto» velger lyst eller mørkt riktig. Deretter kommer lista og
    /// hendelsene.
    pub(crate) fn start_kjernen(&mut self) {
        if let Some((fg, bg)) = tegn::farger() {
            let hex = |(r, g, b): (u8, u8, u8)| format!("#{r:02x}{g:02x}{b:02x}");
            let colors = json!({ "foreground": hex(fg), "background": hex(bg) });
            self.kall("display.set", json!({ "colors": colors }), Svar::Ingenting);
        }
        self.kall("events.subscribe", json!({}), Svar::Abonnert);
    }

    pub(crate) fn løkke(&mut self, terminal: &mut DefaultTerminal, rx: &Receiver<Hendelse>) -> io::Result<()> {
        self.last_innstillinger();
        self.start_kjernen();
        let mut tegne = true;
        while self.ferdig.is_none() {
            if tegne {
                self.forbered_tegning(terminal.size()?);
                // Når teksten i panen ruller, skrives nesten hver celle på nytt.
                // Uten synkronisert oppdatering kan terminalen vise den halvveis.
                execute!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
                terminal.draw(|f| tegn::alt(f, self))?;
                execute!(terminal.backend_mut(), EndSynchronizedUpdate)?;
                let form = self.ønsket_markørform();
                if form != self.markørform {
                    execute!(terminal.backend_mut(), form)?;
                    self.markørform = form;
                }
                tegne = false;
            }

            let første = match rx.recv_timeout(TIKK) {
                Ok(h) => Some(h),
                Err(RecvTimeoutError::Timeout) => {
                    tegne = true;
                    None
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            // Alt som har hopet seg opp, tas før neste tegning, så en strøm av
            // skjermer gir én tegning og ikke én per skjerm.
            for h in første.into_iter().chain(rx.try_iter()) {
                tegne |= self.håndter(h);
            }
            tegne |= self.tikk();
        }
        Ok(())
    }

    /// Regner ut det tegningen og museklikkene bygger på, fra størrelsen på
    /// terminalen, og gir terminalen som vises, størrelsen til boksen.
    pub(crate) fn forbered_tegning(&mut self, størrelse: Size) {
        self.utseende.bredde = crate::utseende::Bredde::nærmest(self.liste_bredde);
        let liste = if self.liste_stripe { tegn::stripebredde(self.utseende.paner) } else { self.liste_bredde };
        self.skjerm = Rect::new(0, 0, størrelse.width, størrelse.height);
        self.visning = tegn::visning(størrelse, liste, self.utseende.paner);
        self.synk_størrelse();
        let rader = tegn::menyrader(self);
        if let Some(popup) = &mut self.popup {
            let antall = popup.antall_treff();
            if let Some(felt) = popup.felt() {
                felt.rull = tegn::følg(felt.valgt, felt.rull, rader, antall);
            }
        }
        let (utsnitt, valgt) = tegn::utsnitt(self);
        self.liste_rull = match valgt.filter(|_| self.liste_følger) {
            Some(valgt) => utsnitt.følg(valgt).rull,
            None => utsnitt.rull,
        };
    }

    /// Det som skjer i hver runde etter at hendelsene er håndtert, og som
    /// bare avhenger av tiden. Sier om det må tegnes på nytt.
    pub(crate) fn tikk(&mut self) -> bool {
        let mut tegne = false;
        if self.kopiert.is_some_and(|t| t.elapsed() >= KOPIERT_VISES) {
            self.kopiert = None;
            tegne = true;
        }
        if self.beskjed.as_ref().is_some_and(|(_, t)| t.elapsed() >= BESKJED_VISES) {
            self.beskjed = None;
            tegne = true;
        }
        if self.forlatt_siden.is_some_and(|t| t.elapsed() >= FORLATT_MAKS) {
            self.forlatt = None;
            self.forlatt_siden = None;
            tegne = true;
        }
        if self.rydd_skall() {
            tegne = true;
        }
        if self.ferdig_med_å_starte() {
            self.oppdater_lista();
            tegne = true;
        }
        if self.repoer_lest.elapsed() >= REPOER_INTERVALL {
            self.les_repoer();
            tegne = true;
        }
        tegne
    }

    pub(crate) fn kall(&mut self, metode: &'static str, params: Value, svar: Svar) {
        match self.ut.kall(metode, params) {
            Ok(id) => {
                self.venter.insert(id, svar);
            }
            Err(feil) => self.ferdig = Some(format!("kjernen: {feil}")),
        }
    }

    pub(crate) fn håndter(&mut self, h: Hendelse) -> bool {
        match h {
            Hendelse::Kjerne(melding) => self.kjerne(melding),
            Hendelse::Term(Event::Key(k)) if k.kind == KeyEventKind::Press => self.tast(k),
            Hendelse::Term(Event::Mouse(m)) => self.mus(m),
            Hendelse::Term(Event::Paste(tekst)) => match &mut self.popup {
                Some(popup) => popup.lim_inn(&tekst),
                None => self.lim_inn(&tekst),
            },
            Hendelse::Mapper(fra, mapper, ferdig) => match &mut self.popup {
                Some(Popup::Velger(velger)) if velger.leser(&fra) => {
                    velger.legg_til(mapper, ferdig);
                    true
                }
                _ => false,
            },
            Hendelse::Term(Event::FocusLost) => {
                self.vert_fokus = false;
                self.fokus_til(false);
                self.musen.take().is_some()
            }
            Hendelse::Term(Event::FocusGained) => {
                self.vert_fokus = true;
                self.fokus_til(true);
                false
            }
            Hendelse::Term(Event::Resize(..)) => true,
            Hendelse::Term(_) => false,
        }
    }
}
