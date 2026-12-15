//! Terminalene i kjernen slik TUI-et og kommandoene ser dem, med tilstanden
//! fra `Status` og etikettene nerdr selv har satt.

use std::path::PathBuf;

use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal as kjernen;

use crate::register::{Claude, Registrert, Tilstand};

/// Terminalen er startet av nerdr, så nerdr kan rydde den.
pub const STARTET: &str = "nerdr.startet";
/// Da du sist var inne i terminalen, i millisekunder siden 1970.
pub const SETT: &str = "nerdr.sett";
/// Terminalen er startet for en Claude, også før den har meldt noen status.
pub const CLAUDE: &str = "nerdr.claude";
/// Mappa `nerdr diff` ba om å vise diffen til.
pub const DIFF: &str = "nerdr.diff";
/// PR-en `nerdr diff` ba om, i et lokalt repo i `DIFF`.
pub const DIFF_PR: &str = "nerdr.diff.pr";
/// Da `nerdr diff` sist ble kjørt, så samme kilde to ganger viser den på nytt.
pub const DIFF_BEDT: &str = "nerdr.diff.bedt";
/// Terminalen som kjørte `nerdr ny`, så Claude-ene en annen Claude starter, kan
/// vises sammen.
pub const FORELDER: &str = "nerdr.forelder";

const CLAUDE_CODE: &str = "claude-code";

/// En Claude som ikke har meldt noen status etter så lang tid, melder trolig
/// aldri, som en eldre Claude Code. Da er den en Claude uten tilstand.
const STARTER_MAKS_MS: u64 = 60_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub id: String,
    /// Id-en til sesjonen i kjernen. Alt som grupperer på sesjon, bruker den,
    /// for navnet kan endres.
    pub sesjon: String,
    pub sesjonsnavn: String,
    pub tittel: String,
    /// Navnet på forgrunnsprosessen, tomt når kjernen ikke vet det.
    pub forgrunn: String,
    pub mappe: PathBuf,
    pub bredde: u16,
    pub høyde: u16,
    pub sett: Option<u64>,
    pub fra_nerdr: bool,
    pub claude: bool,
    pub forelder: Option<String>,
    pub avsluttet: Option<kjernen::Exit>,
    pub status: Option<kjernen::Status>,
    /// Da kjernen startet terminalen, i millisekunder siden 1970.
    pub startet: u64,
    /// Forgrunnens pid når kjernen vet den, ellers terminalens egen. Claude
    /// Code skriver registerfila på sin egen pid.
    pub pid: u32,
    pub diff: Option<Diffkilde>,
}

/// Det `nerdr diff` sist ba appen vise i terminalen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diffkilde {
    pub mappe: PathBuf,
    pub pr: Option<String>,
    pub bedt: u64,
}

fn diffkilde(etiketter: &std::collections::BTreeMap<String, String>) -> Option<Diffkilde> {
    Some(Diffkilde {
        mappe: PathBuf::from(etiketter.get(DIFF)?),
        pr: etiketter.get(DIFF_PR).cloned(),
        bedt: etiketter.get(DIFF_BEDT).and_then(|s| s.parse().ok()).unwrap_or(0),
    })
}

/// Kjernen teller opp id-en for hver ny terminal, så tallet sier hvilken som ble
/// laget først.
pub fn nummer(id: &str) -> u64 {
    id.trim_start_matches('t').parse().unwrap_or(u64::MAX)
}

pub fn fra_kjernen(t: &kjernen::Terminal, sesjoner: &[Session]) -> Terminal {
    let status_claude = t.status.as_ref().and_then(|s| s.app.as_deref()) == Some(CLAUDE_CODE);
    // En kjerne uten sesjoner gir hver terminal sin egen.
    let sesjon = if t.session.is_empty() { t.id.clone() } else { t.session.clone() };
    Terminal {
        id: t.id.clone(),
        sesjonsnavn: sesjoner.iter().find(|s| s.id == sesjon).map_or_else(|| sesjon.clone(), |s| s.name.clone()),
        sesjon,
        tittel: t.title.clone(),
        forgrunn: t.foreground.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        mappe: PathBuf::from(&t.cwd),
        bredde: t.cols,
        høyde: t.rows,
        sett: t.labels.get(SETT).and_then(|s| s.parse().ok()),
        fra_nerdr: t.labels.contains_key(STARTET),
        claude: t.labels.contains_key(CLAUDE) || status_claude,
        forelder: t.labels.get(FORELDER).filter(|f| !f.is_empty()).cloned(),
        avsluttet: t.exit.clone(),
        status: t.status.clone(),
        startet: t.started,
        pid: t.foreground.as_ref().map_or(t.pid, |p| p.pid),
        diff: diffkilde(&t.labels),
    }
}

/// `None` for en status nerdr ikke kjenner, så kortet ikke blir tatt for å
/// vente på deg.
fn tilstand(status: Option<&kjernen::Status>) -> Option<Tilstand> {
    use kjernen::State;
    match status?.state {
        State::Blocked => Some(Tilstand::Spør),
        State::Working => Some(Tilstand::Jobber),
        State::Idle | State::Done => Some(Tilstand::Klar),
        State::Error => Some(Tilstand::Feil),
        State::Other => None,
    }
}

/// Det som står i en terminal når ingenting kjører i den.
const SKALL: [&str; 10] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh", "nu", "elvish"];

impl Terminal {
    /// Et innloggingsskall står med `-` foran, som `-zsh`.
    pub fn bare_skall(&self) -> bool {
        SKALL.contains(&self.forgrunn.trim_start_matches('-'))
    }

    /// Et program står i forgrunnen. Er forgrunnen ukjent, antar vi skallet, så
    /// en terminal som nettopp er startet, ikke tas for å kjøre noe.
    pub fn kjører_program(&self) -> bool {
        self.avsluttet.is_none() && !self.forgrunn.is_empty() && !self.bare_skall()
    }

    /// En Claude nerdr har startet, som ikke har meldt noen status ennå.
    pub fn starter(&self) -> bool {
        self.claude && self.status.is_none() && self.fra_nerdr && crate::nå_ms().saturating_sub(self.startet) < STARTER_MAKS_MS
    }

    /// En Claude heter «claude» også mens skallet den ble startet fra, står i
    /// forgrunnen. Ellers er navnet programmet som kjører.
    pub fn fanenavn(&self) -> &str {
        match self.forgrunn.trim_start_matches('-') {
            _ if self.claude => "claude",
            "" => "terminal",
            navn => navn,
        }
    }

    /// Oppgaven Claude Code skriver i tittelen, etter tegnet som viser om den
    /// jobber (`✳ Fiks testene`). Uten et slikt tegn er tittelen satt av noe
    /// annet, som vertsnavnet.
    pub fn oppgave(&self) -> Option<&str> {
        let mut tegn = self.tittel.chars();
        let første = tegn.next()?;
        let resten = tegn.as_str().strip_prefix(' ')?.trim();
        (!første.is_alphanumeric() && !resten.is_empty()).then_some(resten)
    }

    /// `samtale` er oppslaget i registeret på `pid`. `endret` kommer fra
    /// kjernen, så den er den samme etter en omstart av nerdr.
    pub fn claude(&self, samtale: Option<&Registrert>) -> Claude {
        let fra_kjernen = self.status.as_ref().map_or(0, |s| s.changed);
        Claude {
            tilstand: tilstand(self.status.as_ref()),
            endret: if fra_kjernen > 0 { fra_kjernen } else { samtale.and_then(|s| s.endret).unwrap_or(0) },
            samtale: samtale.map(|s| s.id.clone()),
        }
    }
}

/// En Claude nerdr nettopp har startet, uten status, i en sesjon for seg.
#[cfg(test)]
pub(crate) fn prøve(id: &str) -> Terminal {
    Terminal {
        id: id.into(),
        sesjon: format!("s{}", id.trim_start_matches('t')),
        sesjonsnavn: String::new(),
        tittel: String::new(),
        forgrunn: String::new(),
        mappe: PathBuf::from(format!("/finnes/ikke/{id}")),
        bredde: 80,
        høyde: 24,
        sett: None,
        fra_nerdr: false,
        claude: false,
        forelder: None,
        avsluttet: None,
        status: None,
        startet: 0,
        pid: 0,
        diff: None,
    }
}

#[cfg(test)]
mod tester {
    use super::*;
    use kjernen::{Process, State, Status};
    use std::collections::BTreeMap;

    fn kjerne_terminal(labels: &[(&str, &str)]) -> kjernen::Terminal {
        kjernen::Terminal {
            id: "t3".into(),
            session: "s2".into(),
            command: vec!["claude".into()],
            cwd: "/a/nerdr".into(),
            start_cwd: "/a".into(),
            pid: 10,
            cols: 80,
            rows: 24,
            labels: labels.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>(),
            started: 0,
            exit: None,
            title: "✳ Fiks testene".into(),
            foreground: None,
            status: None,
        }
    }

    fn fra_kjernen_uten(t: &kjernen::Terminal) -> Terminal {
        fra_kjernen(t, &[])
    }

    fn status(state: State, app: Option<&str>) -> Status {
        Status { state, kind: None, message: None, title: None, app: app.map(String::from), changed: 0 }
    }

    #[test]
    fn status_gir_tilstand() {
        let t = |s| tilstand(Some(&status(s, None)));
        assert_eq!(t(State::Blocked), Some(Tilstand::Spør));
        assert_eq!(t(State::Working), Some(Tilstand::Jobber));
        for klar in [State::Idle, State::Done] {
            assert_eq!(t(klar), Some(Tilstand::Klar));
        }
        assert_eq!(t(State::Error), Some(Tilstand::Feil));
        assert_eq!(t(State::Other), None);
        assert_eq!(tilstand(None), None);
    }

    #[test]
    fn uten_etiketter_er_terminalen_ikke_fra_nerdr() {
        let t = fra_kjernen_uten(&kjerne_terminal(&[]));
        assert!(!t.fra_nerdr && !t.claude);
        assert_eq!((t.sett, t.pid, t.forgrunn.as_str()), (None, 10, ""));
        assert_eq!(t.mappe, PathBuf::from("/a/nerdr"));
    }

    #[test]
    fn sesjonen_er_id_en_og_navnet_kommer_fra_sesjonene() {
        let sesjoner = [Session { id: "s2".into(), name: "nerdr-2".into() }];
        let t = fra_kjernen(&kjerne_terminal(&[]), &sesjoner);
        assert_eq!((t.sesjon.as_str(), t.sesjonsnavn.as_str()), ("s2", "nerdr-2"));
        let ukjent = fra_kjernen_uten(&kjerne_terminal(&[]));
        assert_eq!(ukjent.sesjonsnavn, "s2");
        let uten_sesjon = fra_kjernen_uten(&kjernen::Terminal { session: String::new(), ..kjerne_terminal(&[]) });
        assert_eq!(uten_sesjon.sesjon, "t3");
    }

    #[test]
    fn etikettene_gir_startet_sett_og_claude() {
        let t = fra_kjernen_uten(&kjerne_terminal(&[(STARTET, "1"), (SETT, "1234"), (CLAUDE, "1")]));
        assert_eq!(t.sett, Some(1234));
        assert!(t.fra_nerdr && t.claude);
        assert_eq!(fra_kjernen_uten(&kjerne_terminal(&[(SETT, "ikke et tall")])).sett, None);
        assert_eq!(fra_kjernen_uten(&kjerne_terminal(&[(FORELDER, "t3")])).forelder.as_deref(), Some("t3"));
        assert_eq!(fra_kjernen_uten(&kjerne_terminal(&[(FORELDER, "")])).forelder, None);
    }

    #[test]
    fn en_claude_som_aldri_melder_status_starter_ikke_for_alltid() {
        let nå = crate::nå_ms();
        let med_start = |started| fra_kjernen_uten(&kjernen::Terminal { started, ..kjerne_terminal(&[(STARTET, "1"), (CLAUDE, "1")]) });
        assert!(med_start(nå).starter());
        assert!(!med_start(nå - STARTER_MAKS_MS).starter());
    }

    #[test]
    fn claude_code_i_status_er_nok_til_å_være_claude() {
        let mut k = kjerne_terminal(&[]);
        k.status = Some(status(State::Idle, Some("claude-code")));
        assert!(fra_kjernen_uten(&k).claude);
        k.status = Some(status(State::Idle, Some("annet")));
        assert!(!fra_kjernen_uten(&k).claude);
    }

    #[test]
    fn oppgave_er_tittelen_etter_tegnet_til_claude() {
        let med = |tittel: &str| fra_kjernen_uten(&kjernen::Terminal { title: tittel.into(), ..kjerne_terminal(&[]) });
        assert_eq!(med("✳ Fiks testene").oppgave(), Some("Fiks testene"));
        assert_eq!(med("⠐ Fiks testene").oppgave(), Some("Fiks testene"));
        assert_eq!(med("min-maskin.local").oppgave(), None);
        assert_eq!(med("").oppgave(), None);
    }

    #[test]
    fn claude_får_tilstand_fra_status_og_resten_fra_registeret() {
        let mut k = kjerne_terminal(&[]);
        k.status = Some(status(State::Blocked, Some("claude-code")));
        let samtale = Registrert { id: "abc".into(), endret: Some(7) };
        let c = fra_kjernen_uten(&k).claude(Some(&samtale));
        assert_eq!(
            c,
            Claude { tilstand: Some(Tilstand::Spør), endret: 7, samtale: Some("abc".into()) }
        );
        assert_eq!(fra_kjernen_uten(&k).claude(None).samtale, None);
    }

    #[test]
    fn endret_kommer_fra_kjernen_når_den_har_et_tidspunkt() {
        let mut k = kjerne_terminal(&[]);
        let mut s = status(State::Done, Some("claude-code"));
        s.changed = 1_700_000_000_000;
        k.status = Some(s);
        let samtale = Registrert { id: "abc".into(), endret: Some(7) };
        assert_eq!(fra_kjernen_uten(&k).claude(Some(&samtale)).endret, 1_700_000_000_000);
    }

    /// Tom `forgrunn` er en terminal uten kjent forgrunnsprosess.
    fn med_forgrunn(forgrunn: &str, etiketter: &[(&str, &str)]) -> Terminal {
        let mut k = kjerne_terminal(etiketter);
        k.foreground = (!forgrunn.is_empty()).then(|| Process { pid: 1, name: forgrunn.into() });
        fra_kjernen_uten(&k)
    }

    #[test]
    fn skall_også_når_det_er_et_innloggingsskall() {
        let med = |navn: &str| med_forgrunn(navn, &[]);
        assert!(med("zsh").bare_skall() && med("-zsh").bare_skall());
        assert!(!med("nvim").bare_skall() && !med("claude").bare_skall());
    }

    #[test]
    fn fanen_til_en_claude_heter_claude_selv_når_skallet_står_i_forgrunnen() {
        let med = med_forgrunn;
        assert_eq!(med("zsh", &[(CLAUDE, "1")]).fanenavn(), "claude");
        assert_eq!(med("-zsh", &[]).fanenavn(), "zsh");
        assert_eq!(med("nvim", &[]).fanenavn(), "nvim");
        assert_eq!(med("", &[]).fanenavn(), "terminal");
    }

    #[test]
    fn et_program_kjører_bare_når_forgrunnen_er_kjent_og_ikke_et_skall() {
        let med = |forgrunn: &str| med_forgrunn(forgrunn, &[]);
        assert!(med("nvim").kjører_program());
        assert!(!med("-zsh").kjører_program() && !med("").kjører_program());
        let mut ferdig = med("nvim");
        ferdig.avsluttet = Some(kjernen::Exit { code: Some(0), signal: None });
        assert!(!ferdig.kjører_program());
    }
}
