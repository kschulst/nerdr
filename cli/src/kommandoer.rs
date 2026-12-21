//! `liste`, `samtaler` og `ny`: det samme som i appen, for script og agenter.
//!
//! JSON-formatet har `versjon`. Felt legges til, men endres ikke, så det som
//! leser det, ikke slutter å virke.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::{env, fs};

use nerdr_client::agent::{Badge, Claude, ClaudeState, Group, Unseen};
use nerdr_client::claude_code::{ClaudeCode, Conversation};
use nerdr_client::cores::{self, ChooseError, ListedCore};
use nerdr_client::id::{ConversationId, TerminalId};
use nerdr_client::launch::{self, ChatFolderError, Launch};
use nerdr_client::link::{self, ConnectError, IfDown};
use nerdr_client::list::{self, Card, Entry, Layout, Pins, Section};
use nerdr_client::repo::Repo;
use nerdr_client::roster::Roster;
use nerdr_client::search::CONVERSATIONS;
use nerdr_client::terminal::Terminal;
use nerdr_client::text::folder_name;
use nerdr_client::time::{Timestamp, short_age};
use nerdr_core_protocol::Connection;
use nerdr_core_protocol::session::SessionListResult;
use nerdr_core_protocol::terminal::{ListResult, Terminal as CoreTerminal};
use serde_json::{Value, json};

const VERSJON: u32 = 1;

/// Hva `ny` starter: samtalen som fortsettes, navnet, modellen og den første meldingen.
#[derive(Clone, Copy, Default)]
pub struct Valg<'a> {
    pub samtale: Option<&'a str>,
    pub navn: Option<&'a str>,
    pub modell: Option<&'a str>,
    pub prompt: Option<&'a str>,
}

/// Et kort i `liste`. Kommandoene viser bare Claude-er, så kortet har alltid et merke.
struct Oppføring<'a> {
    kort: &'a Card,
    terminal: &'a Terminal,
    merke: Badge,
    claude: Claude,
    /// Fanen i sesjonen, talt fra 0 etter når terminalene ble laget.
    vindu: usize,
    /// Et medlem i et kull som har et kort over seg.
    rykket_inn: bool,
}

/// Gruppert og sortert som lista i appen. Uten kjerne er det ingen Claude-er,
/// og `liste` starter ingen.
pub fn liste(som_json: bool) -> io::Result<()> {
    let claude_code = ClaudeCode::from_env();
    let roster = match koble(IfDown::Leave)? {
        Some(mut c) => roster_fra(&mut c, &claude_code)?,
        None => Roster::default(),
    };
    skriv(&liste_ut(&roster, som_json))
}

/// Det `liste` skriver, uten kjernen, så fasiten kan lages fra en fast liste.
pub(crate) fn liste_ut(roster: &Roster, som_json: bool) -> String {
    // En Claude ingen nerdr har vært inne i, regnes som sett: lista viser hva som venter på deg.
    let kort = list::cards(roster.terminals(), |t| Repo::read(&t.folder), None, true, Unseen::AsSeen, &mut Pins::default(), Timestamp::now());
    let seksjoner = seksjoner(roster, &kort);

    if som_json {
        let alle: Vec<&Oppføring> = seksjoner.iter().flat_map(|(_, rader)| rader).collect();
        return format!("{}\n", liste_json(&alle));
    }
    if seksjoner.is_empty() {
        return "Ingen Claude-er.\n".into();
    }
    let mut ut = String::new();
    for (i, (seksjon, rader)) in seksjoner.iter().enumerate() {
        if i > 0 {
            ut.push('\n');
        }
        let _ = writeln!(ut, "{}", tittel(*seksjon));
        for o in rader {
            let (t, c) = (o.terminal, o.kort);
            let innrykk = if o.rykket_inn { "  " } else { "" };
            let branch = c.branch.as_ref().map(|b| format!(" › {b}")).unwrap_or_default();
            let oppgave = t.task().map(|t| format!("  {t}")).unwrap_or_default();
            let _ = writeln!(ut, "{innrykk}{}  {:<5}  {}  {}{branch}{oppgave}", o.merke.glyph(), t.id.as_str(), t.session_name, c.project);
        }
    }
    ut
}

fn tittel(seksjon: Section) -> &'static str {
    match seksjon {
        Section::Active => "AKTIVE",
        Section::Done => "FERDIGE",
        Section::Waiting => "VENTER",
        Section::Working => "JOBBER",
        Section::Idle => "LEDIGE",
        Section::Recent => "NYLIG",
    }
}

/// Radene i lista, uten kort som ikke er Claude-er. Kullet står samlet, med lederen
/// først og medlemmene rykket inn under den.
fn seksjoner<'a>(roster: &'a Roster, kort: &'a [Card]) -> Vec<(Section, Vec<Oppføring<'a>>)> {
    let oppføring = |c: &'a Card, rykket_inn: bool| -> Option<Oppføring<'a>> {
        let terminal = roster.get(&c.id)?;
        Some(Oppføring {
            kort: c,
            terminal,
            merke: c.badge?,
            claude: Claude::of(terminal, roster.registered(&c.id)),
            vindu: fane(roster.terminals(), terminal),
            rykket_inn,
        })
    };
    list::arrange(kort, Layout::ActiveDone)
        .into_iter()
        .map(|(seksjon, entries)| {
            let rader = entries
                .into_iter()
                .flat_map(|e| match e {
                    Entry::Card(c) => oppføring(c, false).into_iter().collect::<Vec<_>>(),
                    Entry::Batch(b) => {
                        let leder = b.lead.and_then(|c| oppføring(c, false));
                        let rykket_inn = leder.is_some();
                        leder.into_iter().chain(b.cards.iter().filter_map(|c| oppføring(c, rykket_inn))).collect()
                    }
                })
                .collect::<Vec<_>>();
            (seksjon, rader)
        })
        .filter(|(_, rader)| !rader.is_empty())
        .collect()
}

/// Id-ene gjenbrukes aldri, så rekkefølgen på dem er rekkefølgen terminalene ble laget i.
fn fane(alle: &[Terminal], t: &Terminal) -> usize {
    alle.iter().filter(|a| a.session == t.session && a.id < t.id).count()
}

pub fn samtaler(som_json: bool) -> io::Result<()> {
    let claude_code = ClaudeCode::from_env();
    let roster = match koble(IfDown::Leave)? {
        Some(mut c) => roster_fra(&mut c, &claude_code)?,
        None => Roster::default(),
    };
    skriv(&samtaler_ut(&roster, &claude_code, som_json))
}

pub(crate) fn samtaler_ut(roster: &Roster, claude_code: &ClaudeCode, som_json: bool) -> String {
    let samtaler = claude_code.recent(CONVERSATIONS, &kjørende_samtaler(roster));

    if som_json {
        return format!("{}\n", samtaler_json(&samtaler));
    }
    if samtaler.is_empty() {
        return "Ingen tidligere samtaler.\n".into();
    }
    let nå = Timestamp::now();
    let mut ut = String::new();
    for s in &samtaler {
        let _ = writeln!(ut, "{:>4}  {}  {}  {}", short_age(nå.since(s.changed)), s.id, folder_name(&s.folder), s.title);
    }
    ut
}

/// Uten `mappe` fortsettes samtalen i mappa den hørte til.
pub fn ny(mappe: Option<&str>, valg: Valg, som_json: bool) -> io::Result<()> {
    let samtale = valg
        .samtale
        .map(|id| ConversationId::parse(id).ok_or_else(|| io::Error::other(format!("{id} er ikke en id for en samtale"))))
        .transpose()?;
    let claude_code = ClaudeCode::from_env();
    // Uten start, så en feil i argumentene ikke starter en kjerne.
    let mut forbindelse = koble(IfDown::Leave)?;
    let roster = match forbindelse.as_mut() {
        Some(c) => roster_fra(c, &claude_code)?,
        None => Roster::default(),
    };
    if let Some(id) = &samtale
        && let Some(t) = terminal_med_samtale(&roster, id)
    {
        return Err(io::Error::other(format!("samtalen {id} kjører alt, i {}", t.id)));
    }
    // To Claude-er som skriver til samme samtale, ødelegger den for begge.
    if let Some(id) = &samtale
        && claude_code.running().contains(id)
    {
        return Err(io::Error::other(format!("samtalen {id} kjører alt, i en annen kjerne eller utenfor nerdr")));
    }
    let mappe: PathBuf = match (mappe, &samtale) {
        (Some(mappe), _) => {
            fs::canonicalize(mappe).map_err(|feil| io::Error::other(format!("fant ikke mappa {mappe}: {feil}")))?
        }
        (None, Some(id)) => {
            claude_code.find(id).ok_or_else(|| io::Error::other(format!("fant ingen samtale med id {id}")))?.folder
        }
        (None, None) => unreachable!("main krever mappe eller --fortsett"),
    };
    if !mappe.is_dir() {
        return Err(io::Error::other(format!("{} er ikke en mappe", mappe.display())));
    }

    let mut c = match forbindelse {
        Some(c) => c,
        None => koble(IfDown::Start)?.ok_or_else(|| io::Error::other("fikk ikke kontakt med kjernen"))?,
    };
    let forelder = env::var("NERDR_CORE_TERMINAL").ok().filter(|t| !t.is_empty()).map(TerminalId::from);
    let params = launch::with_links_from_settings(launch::claude(
        &mappe,
        Launch {
            conversation: samtale.as_ref(),
            name: valg.navn,
            model: valg.modell,
            prompt: valg.prompt,
            parent: forelder.as_ref(),
        },
    ));
    let svar = c.request("terminal.start", json!(params)).map_err(kjernefeil)?;
    let startet: CoreTerminal = serde_json::from_value(svar).map_err(io::Error::other)?;
    // Kjernen kan ha lagt et tall på navnet, og svaret har bare id-en.
    let svar = c.request("session.list", json!({})).map_err(kjernefeil)?;
    let sesjoner: SessionListResult = serde_json::from_value(svar).map_err(io::Error::other)?;
    let t = Terminal::from_core(&startet, &sesjoner.sessions);

    skriv(&if som_json {
        format!("{}\n", ny_json(&t, &mappe, valg.navn))
    } else {
        format!("Startet Claude i {} ({}, sesjonen {}).\n", mappe.display(), t.id, t.session_name)
    })
}

pub fn ny_chat(valg: Valg, som_json: bool) -> io::Result<()> {
    let mappe = launch::chat_folder().map_err(chatmappefeil)?;
    ny(Some(&mappe.to_string_lossy()), valg, som_json)
}

/// `println!` får panikk når den som leser, lukker, som `nerdr samtaler | head`.
pub fn skriv(tekst: &str) -> io::Result<()> {
    match io::stdout().lock().write_all(tekst.as_bytes()) {
        Err(feil) if feil.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        res => res,
    }
}

pub(crate) fn kjernefeil(feil: nerdr_core_protocol::Error) -> io::Error {
    io::Error::other(format!("kjernen svarte med feil: {feil}"))
}

/// `None` når ingen kjerne lytter og `IfDown::Leave`.
pub(crate) fn koble(hvis_nede: IfDown) -> io::Result<Option<Connection>> {
    Ok(link::connect_blocking(&kjernen()?, hvis_nede).map_err(norsk_tilkoblingsfeil)?.map(|(c, _)| c))
}

static ØNSKET_KJERNE: OnceLock<Option<String>> = OnceLock::new();

/// `--kjerne`, én gang fra `main`.
pub fn velg_kjerne(kjerne: Option<String>) {
    let _ = ØNSKET_KJERNE.set(kjerne);
}

pub(crate) fn ønsket_kjerne() -> Option<&'static str> {
    ØNSKET_KJERNE.get().and_then(|k| k.as_deref())
}

pub(crate) fn kjernen() -> io::Result<link::Core> {
    cores::choose(ønsket_kjerne()).map_err(norsk_valgfeil)
}

pub(crate) fn norsk_valgfeil(feil: ChooseError) -> io::Error {
    match feil {
        ChooseError::NotFound(kjerne) => io::Error::other(format!("ingen kjerne heter {kjerne}. `nerdr kjerner` viser dem som finnes")),
        ChooseError::SameName(navn, kjerner) => {
            io::Error::other(format!("flere kjerner heter {navn}, så bruk id-en med --kjerne:\n{}", kjerne_rader(&kjerner)))
        }
        ChooseError::Several(kjerner) => {
            io::Error::other(format!("det finnes flere kjerner, så si hvilken med --kjerne:\n{}", kjerne_rader(&kjerner)))
        }
        ChooseError::Io(feil) => feil,
    }
}

fn kjerne_rader(kjerner: &[ListedCore]) -> String {
    let rad = |k: &ListedCore| match &k.name {
        Some(navn) => format!("  {}  {navn}", k.id),
        None => format!("  {}", k.id),
    };
    kjerner.iter().map(rad).collect::<Vec<_>>().join("\n")
}

/// `alle` tar med restene etter kjerner som aldri fikk navn, som testkjerner.
pub fn kjerner(som_json: bool, alle: bool) -> io::Result<()> {
    skriv(&kjerner_ut(&cores::list(alle)?, som_json))
}

pub(crate) fn kjerner_ut(kjerner: &[ListedCore], som_json: bool) -> String {
    if som_json {
        let kjerner: Vec<_> = kjerner
            .iter()
            .map(|k| json!({ "id": k.id, "navn": k.name, "kjører": k.running, "kjerneversjon": k.version, "terminaler": k.terminals }))
            .collect();
        return format!("{}\n", json!({ "versjon": VERSJON, "kjerner": kjerner }));
    }
    if kjerner.is_empty() {
        return "Ingen kjerner.\n".into();
    }
    let rader: Vec<[String; 5]> = kjerner
        .iter()
        .map(|k| {
            [
                k.id.clone(),
                k.name.clone().unwrap_or_default(),
                if k.running { "kjører" } else { "stoppet" }.to_string(),
                k.version.clone().unwrap_or_default(),
                k.terminals.map(|n| n.to_string()).unwrap_or_default(),
            ]
        })
        .collect();
    let topp = ["ID", "NAVN", "TILSTAND", "VERSJON", "TERMINALER"].map(String::from);
    let bredde = |kolonne: usize| std::iter::once(&topp).chain(&rader).map(|r| r[kolonne].chars().count()).max().unwrap_or(0);
    let bredder = [bredde(0), bredde(1), bredde(2), bredde(3)];
    let mut ut = String::new();
    for rad in std::iter::once(&topp).chain(&rader) {
        let mut linje = String::new();
        for (kolonne, b) in bredder.iter().enumerate() {
            linje += &format!("{:<b$}  ", rad[kolonne]);
        }
        linje += &rad[4];
        ut += linje.trim_end();
        ut.push('\n');
    }
    ut
}

pub(crate) fn norsk_tilkoblingsfeil(feil: ConnectError) -> io::Error {
    match feil {
        ConnectError::CoreNotRunnable { binary, source } => {
            io::Error::new(source.kind(), format!("Fant ikke eller kunne ikke starte {}: {source}", binary.display()))
        }
        ConnectError::CoreFailed { message, .. } if !message.is_empty() => io::Error::other(message),
        ConnectError::CoreFailed { binary, status, .. } => io::Error::other(format!("{} avsluttet med {status}", binary.display())),
        ConnectError::CoreDidNotStart => io::Error::other("kjernen startet ikke"),
        ConnectError::HelloFailed(feil) => io::Error::other(format!("hello mot kjernen feilet: {feil}")),
        ConnectError::Io(feil) => feil,
    }
}

fn chatmappefeil(feil: ChatFolderError) -> io::Error {
    let grunn = match feil {
        ChatFolderError::HomeNotFound => "fant ikke hjemmemappa".to_string(),
        ChatFolderError::Io(feil) => feil.to_string(),
    };
    io::Error::other(format!("fikk ikke laget mappa for chat: {grunn}"))
}

pub(crate) fn roster_fra(c: &mut Connection, claude_code: &ClaudeCode) -> io::Result<Roster> {
    let svar = c.request("terminal.list", json!({})).map_err(kjernefeil)?;
    let liste: ListResult = serde_json::from_value(svar).map_err(io::Error::other)?;
    let mut roster = Roster::default();
    roster.replace(&liste, &|pid| claude_code.registered(pid));
    Ok(roster)
}

/// Samtalene som kjører i terminalene i kjernen, fra registeret.
fn kjørende_samtaler(roster: &Roster) -> HashSet<ConversationId> {
    levende(roster).filter_map(|t| roster.registered(&t.id)).map(|r| r.conversation.clone()).collect()
}

fn terminal_med_samtale<'a>(roster: &'a Roster, id: &ConversationId) -> Option<&'a Terminal> {
    levende(roster).find(|t| roster.registered(&t.id).is_some_and(|r| r.conversation == *id))
}

fn levende(roster: &Roster) -> impl Iterator<Item = &Terminal> {
    roster.terminals().iter().filter(|t| t.exit().is_none())
}

/// Det `liste --json` skriver. Feltnavnene er kontrakten med script og agenter,
/// så de endres ikke, og fasiten låser dem. `pane` er terminal-id-en, som `terminal`,
/// og `sesjon` er navnet på sesjonen.
fn liste_json(oppføringer: &[&Oppføring]) -> Value {
    let sesjoner: Vec<_> = oppføringer
        .iter()
        .map(|o| {
            let (t, c) = (o.terminal, &o.claude);
            let repo = Repo::read(&t.folder);
            json!({
                "pane": t.id,
                "terminal": t.id,
                "sesjon": t.session_name,
                "sesjon_id": t.session,
                "vindu": o.vindu.to_string(),
                "tilstand": c.state.map(tilstand),
                "merke": merke(o.merke),
                "gruppe": gruppe(o.merke.group()),
                "endret": c.changed.millis(),
                "mappe": t.folder,
                "repo": repo.as_ref().map(|r| &r.name),
                "branch": repo.and_then(|r| r.branch),
                "oppgave": t.task(),
                "samtale": c.conversation,
                "sett": t.labels.seen.map(Timestamp::millis),
                "forelder": t.labels.parent,
            })
        })
        .collect();
    json!({ "versjon": VERSJON, "sesjoner": sesjoner })
}

fn samtaler_json(samtaler: &[Conversation]) -> Value {
    let samtaler: Vec<_> = samtaler
        .iter()
        .map(|s| json!({ "id": s.id, "mappe": s.folder, "tittel": s.title, "endret": s.changed.millis() }))
        .collect();
    json!({ "versjon": VERSJON, "samtaler": samtaler })
}

fn ny_json(t: &Terminal, mappe: &Path, navn: Option<&str>) -> Value {
    json!({
        "versjon": VERSJON,
        "sesjon": t.session_name,
        "sesjon_id": t.session,
        "pane": t.id,
        "terminal": t.id,
        "mappe": mappe,
        "navn": navn,
    })
}

/// Verdiene står i JSON og endres ikke, så `Asking` er fortsatt «venter» her.
fn tilstand(t: ClaudeState) -> &'static str {
    match t {
        ClaudeState::Asking => "venter",
        ClaudeState::Working => "jobber",
        ClaudeState::Ready => "klar",
        ClaudeState::Failed => "feil",
    }
}

/// Står i JSON fra `nerdr liste`, og endres ikke.
fn merke(b: Badge) -> &'static str {
    match b {
        Badge::Asking => "spør",
        Badge::Failed => "feil",
        Badge::Unread => "ulest",
        Badge::Working => "jobber",
        Badge::Seen => "sett",
        Badge::Starting => "starter",
    }
}

/// Står i JSON fra `nerdr liste`, og endres ikke.
fn gruppe(g: Group) -> &'static str {
    match g {
        Group::Waiting => "venter",
        Group::Working => "jobber",
        Group::Done => "ferdig",
    }
}

#[cfg(test)]
mod tester {
    use super::*;

    fn kjerne(id: &str, navn: Option<&str>, kjører: bool) -> ListedCore {
        ListedCore {
            id: id.into(),
            name: navn.map(String::from),
            running: kjører,
            version: kjører.then(|| "0.19.0".into()),
            terminals: kjører.then_some(3),
        }
    }

    #[test]
    fn kjerner_viser_tilstanden_og_json_har_versjon() {
        let kjerner = [kjerne("default", Some("main"), true), kjerne("k7f3", Some("fagdag"), false)];
        assert_eq!(
            kjerner_ut(&kjerner, false),
            "ID       NAVN    TILSTAND  VERSJON  TERMINALER\n\
             default  main    kjører    0.19.0   3\n\
             k7f3     fagdag  stoppet\n"
        );
        let v: Value = serde_json::from_str(&kjerner_ut(&kjerner, true)).unwrap();
        assert_eq!(v["versjon"], 1);
        assert_eq!(v["kjerner"][1], json!({ "id": "k7f3", "navn": "fagdag", "kjører": false, "kjerneversjon": null, "terminaler": null }));
        assert_eq!(kjerner_ut(&[], false), "Ingen kjerner.\n");
    }

    #[test]
    fn flere_kjerner_uten_valg_gir_lista() {
        let feil = norsk_valgfeil(ChooseError::Several(vec![kjerne("default", None, true), kjerne("k7f3", Some("fagdag"), true)]));
        assert_eq!(feil.to_string(), "det finnes flere kjerner, så si hvilken med --kjerne:\n  default\n  k7f3  fagdag");
    }

    #[test]
    fn kjernen_som_ikke_kan_startes_gir_norsk_tekst() {
        let feil = ConnectError::CoreNotRunnable {
            binary: "/finnes/ikke".into(),
            source: io::Error::from(io::ErrorKind::NotFound),
        };
        let tekst = norsk_tilkoblingsfeil(feil).to_string();
        assert!(tekst.starts_with("Fant ikke eller kunne ikke starte /finnes/ikke: "), "{tekst}");
    }

    #[test]
    fn kjernen_som_skriver_en_feil_får_den_teksten_og_ellers_avslutningen() {
        use std::os::unix::process::ExitStatusExt;
        let status = std::process::ExitStatus::from_raw(256);
        let feil = |message: &str| ConnectError::CoreFailed { binary: "/bin/kjerne".into(), status, message: message.into() };
        assert_eq!(norsk_tilkoblingsfeil(feil("noe feilet")).to_string(), "noe feilet");
        assert_eq!(norsk_tilkoblingsfeil(feil("")).to_string(), "/bin/kjerne avsluttet med exit status: 1");
    }

    #[test]
    fn kjernen_som_ikke_starter_eller_ikke_svarer_gir_norsk_tekst() {
        assert_eq!(norsk_tilkoblingsfeil(ConnectError::CoreDidNotStart).to_string(), "kjernen startet ikke");
        assert_eq!(
            norsk_tilkoblingsfeil(ConnectError::HelloFailed("tidsavbrudd".into())).to_string(),
            "hello mot kjernen feilet: tidsavbrudd"
        );
    }

    #[test]
    fn chatmappa_som_ikke_kan_lages_gir_norsk_tekst() {
        assert_eq!(chatmappefeil(ChatFolderError::HomeNotFound).to_string(), "fikk ikke laget mappa for chat: fant ikke hjemmemappa");
    }


    fn nøkler(v: &Value) -> Vec<&str> {
        let mut nøkler: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        nøkler.sort();
        nøkler
    }

    fn terminal(id: &str, sesjon: &str) -> Terminal {
        let kjerne: CoreTerminal = serde_json::from_value(json!({
            "id": id, "session": format!("id-{sesjon}"), "command": ["claude"], "cwd": "/nonexistent/nerdr",
            "start_cwd": "/nonexistent/nerdr", "pid": 1, "cols": 80, "rows": 24, "started": 0, "labels": {}
        }))
        .unwrap();
        Terminal::from_core(&kjerne, &[nerdr_core_protocol::session::Session { id: format!("id-{sesjon}"), name: sesjon.into() }])
    }

    #[test]
    fn samtale_i_registeret_på_pid_kjører_selv_uten_claude_merke() {
        let liste: nerdr_core_protocol::terminal::ListResult = serde_json::from_value(json!({
            "terminals": [{ "id": "t1", "session": "s1", "command": ["zsh"], "cwd": "/a", "pid": 42,
                            "cols": 80, "rows": 24, "labels": {}, "started": 1 }],
            "sessions": [{ "id": "s1", "name": "a" }]
        }))
        .unwrap();
        let samtale = ConversationId::parse("abc").unwrap();
        let mut roster = Roster::default();
        roster.replace(&liste, &|pid| {
            (pid == 42).then(|| nerdr_client::agent::Registered { conversation: ConversationId::parse("abc").unwrap(), changed: None })
        });

        assert!(!roster.terminals()[0].claude);
        assert!(kjørende_samtaler(&roster).contains(&samtale));
        assert_eq!(terminal_med_samtale(&roster, &samtale).map(|t| t.id.to_string()), Some("t1".into()));
    }

    #[test]
    fn vinduet_er_fanen_i_sesjonen_etter_id() {
        let alle = [terminal("t10", "a"), terminal("t2", "b"), terminal("t3", "a"), terminal("t9", "a")];

        let faner: Vec<usize> = alle.iter().map(|t| fane(&alle, t)).collect();

        assert_eq!(faner, [2, 0, 0, 1]);
    }

    #[test]
    fn samtaler_json_har_kontraktens_felt() {
        let s = Conversation {
            id: ConversationId::parse("00000000-0000-0000-0000-000000000000").unwrap(),
            folder: PathBuf::from("/nonexistent/nerdr"),
            title: "Fiks testene".to_string(),
            changed: Timestamp::from_millis(1_700_000_000_000),
        };

        let v = samtaler_json(&[s]);

        assert_eq!(nøkler(&v), ["samtaler", "versjon"]);
        assert_eq!(v["versjon"], 1);
        let e = &v["samtaler"][0];
        assert_eq!(nøkler(e), ["endret", "id", "mappe", "tittel"]);
        assert_eq!(e["endret"], 1_700_000_000_000u64);
        assert_eq!(e["mappe"], "/nonexistent/nerdr");
        assert_eq!(e["tittel"], "Fiks testene");
    }

    #[test]
    fn ny_json_har_kontraktens_felt() {
        let v = ny_json(&terminal("t3", "nerdr"), Path::new("/nonexistent/nerdr"), Some("navn"));

        assert_eq!(nøkler(&v), ["mappe", "navn", "pane", "sesjon", "sesjon_id", "terminal", "versjon"]);
        assert_eq!(v["versjon"], 1);
        assert_eq!(v["sesjon"], "nerdr");
        assert_eq!(v["sesjon_id"], "id-nerdr");
        assert_eq!(v["pane"], "t3");
        assert_eq!(v["terminal"], "t3");
        assert_eq!(v["mappe"], "/nonexistent/nerdr");
        assert_eq!(v["navn"], "navn");
    }

    #[test]
    fn ny_json_navn_kan_være_null() {
        let v = ny_json(&terminal("t3", "nerdr"), Path::new("/nonexistent/nerdr"), None);

        assert!(v["navn"].is_null());
    }
}
