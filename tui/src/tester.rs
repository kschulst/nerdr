//! Tester av `App` uten kjerne: `Falsk` husker kallene og gir samtalene testen
//! har bestemt, og `Prøve` gir `App` hendelsene kjernen ville sendt.

mod agenter;
mod faner;
mod hendelser;
mod historikk;
mod klikk;
mod panen;
mod plass;
mod popup;
mod sesjoner;
mod tilkobling;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nerdr_core_protocol::rpc::{JsonRpc, Notification, RpcError};
use nerdr_core_protocol::screen::{Row, Run, Style};
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::{self as kjernen, State, Status};
use nerdr_client::agent::Registered;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::event::Event as KjerneHendelse;
use nerdr_client::id::ConversationId;
use nerdr_client::time::Timestamp;
use ratatui::Terminal as Skjerm;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Size;
use ratatui::text::Span;
use serde::Serialize;
use serde_json::{Value, json};

use crate::omverden::{Melding, Omverden};
use crate::{App, Hendelse, taster, tegn};

#[derive(Default)]
struct Logg {
    /// Alle kall, med id-en de fikk.
    alle: Vec<(u64, &'static str, Value)>,
    /// Kallene siden sist `kalt` ble spurt.
    sendt: Vec<(&'static str, Value)>,
    samtaler: HashMap<u32, Registered>,
}

struct Falsk(Rc<RefCell<Logg>>);

impl Omverden for Falsk {
    fn kall(&mut self, metode: &'static str, params: Value) -> io::Result<u64> {
        let mut logg = self.0.borrow_mut();
        let id = logg.alle.len() as u64 + 1;
        logg.alle.push((id, metode, params.clone()));
        logg.sendt.push((metode, params));
        Ok(id)
    }

    fn kopier(&mut self, _: &str) -> bool {
        true
    }

    fn registrert(&self, pid: u32) -> Option<Registered> {
        self.0.borrow().samtaler.get(&pid).cloned()
    }

    fn utenfor_kjernen(&self, _: &[u32]) -> usize {
        0
    }
}

/// En terminal slik kjernen sender den, uten etiketter og status, nettopp
/// startet i en sesjon for seg. Mappa er `/finnes/ikke/<id>`, så hvert kort har
/// sitt eget navn.
pub fn kjerne_terminal(id: &str) -> kjernen::Terminal {
    kjernen::Terminal {
        id: id.into(),
        session: format!("s{}", id.trim_start_matches('t')),
        command: vec!["claude".into()],
        cwd: format!("/finnes/ikke/{id}"),
        start_cwd: "/finnes/ikke".into(),
        pid: 100 + id.trim_start_matches('t').parse::<u32>().unwrap_or(0),
        cols: 80,
        rows: 24,
        labels: BTreeMap::new(),
        started: nerdr_client::time::Timestamp::now().millis(),
        exit: None,
        title: String::new(),
        foreground: None,
        status: None,
    }
}

/// En terminal nerdr har startet for en Claude, uten status.
pub fn nerdr_claude(id: &str) -> kjernen::Terminal {
    let mut t = kjerne_terminal(id);
    t.labels = BTreeMap::from([("nerdr.startet".into(), "1".into()), ("nerdr.claude".into(), "1".into())]);
    t
}

/// To Claude-er i hver sin sesjon, `t1` og `t2`.
pub fn to_claude(første: State, andre: State) -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", første);
    p.claude("t2", andre);
    p
}

/// Id-en `Prøve::start` gir sesjonen med navnet.
pub fn sesjon_id(navn: &str) -> String {
    format!("s-{navn}")
}

/// Tasten slik kjernen får den fra en tast som er trykket.
pub fn tast(key: &str, mods: &[&str]) -> Value {
    json!({ "type": "key", "key": key, "mods": mods, "action": "press", "text": null, "unshifted": null })
}

pub fn status(state: State, changed: u64) -> Status {
    Status { state, kind: None, message: None, title: None, app: Some("claude-code".into()), changed }
}

pub struct Prøve {
    pub app: App,
    logg: Rc<RefCell<Logg>>,
    /// Det kjernen har. Hendelsene endrer lista, og `events.subscribe` gir den.
    pub kjerne: Vec<kjernen::Terminal>,
    pub sesjoner: Vec<Session>,
}

impl Prøve {
    /// En nerdr som har startet og fått en tom liste fra kjernen.
    pub fn ny() -> Prøve {
        let mut p = Prøve::uten_svar();
        p.lista();
        p
    }

    /// En nerdr som har bedt om lista, og ikke har fått den.
    pub fn uten_svar() -> Prøve {
        let logg = Rc::new(RefCell::new(Logg::default()));
        let (tx, _) = std::sync::mpsc::channel();
        let mut app = App::ny(Box::new(Falsk(logg.clone())), tx);
        app.prefiks = taster::Prefiks::default();
        app.claude_code = ClaudeCode::at("/finnes/ikke");
        let mut p = Prøve { app, logg, kjerne: Vec::new(), sesjoner: Vec::new() };
        p.app.start_kjernen();
        p
    }

    /// Svarer på `events.subscribe` med det kjernen har nå.
    pub fn lista(&mut self) {
        let liste = json!({ "terminals": self.kjerne, "sessions": self.sesjoner });
        self.svar_på("events.subscribe", liste);
    }

    /// Id-en til det siste kallet til `metode` som ikke er besvart.
    fn ubesvart(&self, metode: &str) -> Option<u64> {
        let logg = self.logg.borrow();
        logg.alle.iter().rev().find(|(id, m, _)| *m == metode && self.app.venter.contains_key(id)).map(|(id, ..)| *id)
    }

    /// Svarer på det siste kallet til `metode` som ikke er besvart.
    pub fn svar_på(&mut self, metode: &str, svar: Value) {
        let id = self.ubesvart(metode).unwrap_or_else(|| panic!("ingen ubesvart {metode}"));
        self.melding(Melding::Svar { id, svar: Ok(svar) });
    }

    pub fn feil_med(&mut self, metode: &str, kind: nerdr_core_protocol::ErrorKind, tekst: &str) {
        let id = self.ubesvart(metode).unwrap_or_else(|| panic!("ingen ubesvart {metode}"));
        self.melding(Melding::Svar { id, svar: Err(RpcError::new(kind, tekst)) });
    }

    pub fn melding(&mut self, m: Melding) -> bool {
        self.app.håndter(Hendelse::Kjerne(m))
    }

    pub fn varsel(&mut self, metode: &str, params: impl Serialize) -> bool {
        let params = serde_json::to_value(params).expect("serialiserbar");
        self.melding(Melding::Hendelse(KjerneHendelse::parse(Notification { jsonrpc: JsonRpc, method: metode.into(), params })))
    }

    /// `events.started` for en terminal nerdr har startet i sesjonen med
    /// navnet: uten status, med etikettene `nerdr.startet` og `nerdr.claude`.
    pub fn start(&mut self, id: &str, sesjon: &str) {
        let mut t = nerdr_claude(id);
        t.session = sesjon_id(sesjon);
        self.start_i_sesjon(t, sesjon);
    }

    /// `events.started` for en ferdig terminal. Finnes ikke sesjonen, kommer
    /// `events.session` først, med navnet til mappa, som i kjernen.
    pub fn start_terminal(&mut self, t: kjernen::Terminal) {
        let navn = nerdr_client::text::folder_name(std::path::Path::new(&t.cwd));
        self.start_i_sesjon(t, &navn);
    }

    fn start_i_sesjon(&mut self, t: kjernen::Terminal, sesjonsnavn: &str) {
        self.ny_sesjon(&t.session, sesjonsnavn);
        self.kjerne.push(t.clone());
        self.varsel("events.started", t);
    }

    fn ny_sesjon(&mut self, id: &str, navn: &str) {
        if !self.sesjoner.iter().any(|s| s.id == id) {
            let sesjon = Session { id: id.into(), name: navn.into() };
            self.sesjoner.push(sesjon.clone());
            self.varsel("events.session", sesjon);
        }
    }

    /// En Claude med status, som en nerdr ikke har startet.
    pub fn claude(&mut self, id: &str, state: State) {
        self.claude_ved(id, state, 1);
    }

    pub fn claude_ved(&mut self, id: &str, state: State, changed: u64) {
        match self.kjerne.iter().any(|t| t.id == id) {
            true => self.status(id, Some(status(state, changed))),
            false => {
                let mut t = kjerne_terminal(id);
                t.status = Some(status(state, changed));
                self.start_terminal(t);
            }
        }
    }

    pub fn status(&mut self, id: &str, status: Option<Status>) {
        self.kjerne.iter_mut().find(|t| t.id == id).expect("terminalen finnes").status = status.clone();
        self.varsel("events.status", json!({ "id": id, "status": status }));
    }

    pub fn endre(&mut self, id: &str, f: impl FnOnce(&mut kjernen::Terminal)) -> &kjernen::Terminal {
        let t = self.kjerne.iter_mut().find(|t| t.id == id).expect("terminalen finnes");
        f(t);
        self.kjerne.iter().find(|t| t.id == id).unwrap()
    }

    pub fn fjern(&mut self, id: &str) {
        self.kjerne.retain(|t| t.id != id);
        self.varsel("events.removed", json!({ "id": id }));
    }

    pub fn samtale(&mut self, pid: u32, id: &str, endret: u64) {
        self.logg.borrow_mut().samtaler.insert(pid, Registered { conversation: ConversationId::parse(id).unwrap(), changed: Some(Timestamp::from_millis(endret)) });
    }

    /// `"C-b"`, `"Enter"` eller ett tegn.
    pub fn tast(&mut self, tast: &str) {
        let (mods, navn) = match tast.strip_prefix("C-") {
            Some(rest) => (KeyModifiers::CONTROL, rest),
            None => (KeyModifiers::NONE, tast),
        };
        let kode = match navn {
            "Enter" => KeyCode::Enter,
            "Esc" => KeyCode::Esc,
            n => KeyCode::Char(n.chars().next().expect("en tast")),
        };
        self.app.håndter(Hendelse::Term(Event::Key(KeyEvent::new(kode, mods))));
    }

    pub fn tast_med(&mut self, kode: KeyCode, mods: KeyModifiers) {
        self.app.håndter(Hendelse::Term(Event::Key(KeyEvent::new(kode, mods))));
    }

    pub fn lim_inn(&mut self, tekst: &str) {
        self.app.håndter(Hendelse::Term(Event::Paste(tekst.into())));
    }

    pub fn fokus(&mut self, fokusert: bool) {
        let e = if fokusert { Event::FocusGained } else { Event::FocusLost };
        self.app.håndter(Hendelse::Term(e));
    }

    /// Det som er sendt til terminalene med `terminal.input` siden sist.
    pub fn sendt_input(&mut self) -> Vec<Value> {
        let kall = self.kalt();
        kall.into_iter()
            .filter(|(m, _)| *m == "terminal.input")
            .flat_map(|(_, p)| p["events"].as_array().cloned().unwrap_or_default())
            .collect()
    }

    pub fn mus(&mut self, kind: MouseEventKind, x: u16, y: u16) {
        let m = MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE };
        self.app.håndter(Hendelse::Term(Event::Mouse(m)));
    }

    /// Ned og opp, som terminalen sender det. Tegner først, så oppsettet er
    /// det en bruker ser.
    pub fn klikk(&mut self, x: u16, y: u16) {
        self.skjerm();
        self.mus(MouseEventKind::Down(MouseButton::Left), x, y);
        self.mus(MouseEventKind::Up(MouseButton::Left), x, y);
    }

    /// Ruta midt i `tekst` der den står første gang på skjermen.
    pub fn finn(&mut self, tekst: &str) -> (u16, u16) {
        let skjerm = self.skjerm();
        let (y, linje) = skjerm.iter().enumerate().find(|(_, l)| l.contains(tekst)).expect("teksten står på skjermen");
        let start = linje[..linje.find(tekst).unwrap()].chars().count();
        ((start + tekst.chars().count() / 2) as u16, y as u16)
    }

    /// Kallene til kjernen siden sist.
    pub fn kalt(&mut self) -> Vec<(&'static str, Value)> {
        std::mem::take(&mut self.logg.borrow_mut().sendt)
    }

    pub fn kalt_metoder(&mut self) -> Vec<&'static str> {
        self.kalt().into_iter().map(|(m, _)| m).collect()
    }

    pub fn skjerm(&mut self) -> Vec<String> {
        self.skjerm_med(120, 40)
    }

    pub fn skjerm_med(&mut self, bredde: u16, høyde: u16) -> Vec<String> {
        let mut terminal = Skjerm::new(TestBackend::new(bredde, høyde)).expect("testbackend");
        self.app.forbered_tegning(Size::new(bredde, høyde));
        terminal.draw(|f| tegn::alt(f, &self.app)).expect("tegning");
        let buf = terminal.backend().buffer();
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect()
    }
}

/// Radene til en skjerm med celler på én kolonne, og to for brede tegn, som
/// kjernen sender dem.
pub fn rader(linjer: &[&str]) -> Vec<Row> {
    linjer
        .iter()
        .map(|linje| {
            let mut runs: Vec<Run> = Vec::new();
            for c in linje.chars() {
                let bredde = Span::raw(c.to_string()).width().max(1) as u8;
                match runs.last_mut() {
                    Some(run) if run.width == bredde => run.text.push(c),
                    _ => runs.push(Run { text: c.to_string(), width: bredde, cluster: false, style: Style::default() }),
                }
            }
            Row { runs, wrapped: false }
        })
        .collect()
}

/// Terminalene spørsmålet i popupen stopper, når det er et slikt spørsmål.
pub fn stoppes(p: &Prøve) -> Option<Vec<String>> {
    match &p.app.spørsmål()?.svar {
        crate::Ja::Stopp(terminaler) => Some(terminaler.iter().map(|t| t.to_string()).collect()),
        _ => None,
    }
}

pub fn for_lenge_siden(tid: Duration) -> Instant {
    Instant::now().checked_sub(tid).expect("maskinen har gått lenge nok")
}
