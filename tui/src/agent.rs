//! Det et kort i agentlista står for.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nerdr_core_protocol::terminal::Exit;
use nerdr_kjerne::merke::Merke;
use nerdr_kjerne::register::{Claude, Samtale};
use nerdr_kjerne::terminaler::Terminal;

pub enum Agent {
    Claude(Claude),
    /// Startet av nerdr, men har ikke meldt noen status ennå.
    Starter { mappe: PathBuf },
    /// Programmet endte på en måte som kan ha en feilmelding, så kortet står til
    /// du lukker det og feilen kan leses.
    Avsluttet { mappe: PathBuf, exit: Exit },
    /// Claude-en er borte, men et program står igjen i en annen terminal i
    /// sesjonen, så sesjonen ryddes ikke.
    Rest { mappe: PathBuf, program: String },
}

impl Agent {
    pub fn claude(&self) -> Option<&Claude> {
        match self {
            Agent::Claude(c) => Some(c),
            _ => None,
        }
    }

    pub fn merke(&self, sett: u64) -> Merke {
        match self {
            Agent::Claude(c) => Merke::fra(c, sett),
            Agent::Starter { .. } => Merke::Starter,
            Agent::Avsluttet { .. } | Agent::Rest { .. } => Merke::Sett,
        }
    }

    pub fn mappe(&self) -> Option<&Path> {
        match self {
            Agent::Claude(c) => c.mappe.as_deref(),
            Agent::Starter { mappe } | Agent::Avsluttet { mappe, .. } | Agent::Rest { mappe, .. } => Some(mappe),
        }
    }

    pub fn endret(&self) -> Option<u64> {
        self.claude().map(|c| c.endret)
    }
}

/// Kortet en terminal har, eller `None` når den ikke er en Claude nerdr viser.
/// `stoppet` er terminaler nerdr selv har bedt kjernen fjerne, som ikke skal
/// vises som avsluttet mens kjernen rekker å svare.
pub fn agent(t: &Terminal, samtale: Option<&Samtale>, stoppet: bool) -> Option<Agent> {
    if let Some(exit) = &t.avsluttet {
        // Bare det nerdr har startet, ryddes, og bare det som endte uten feil.
        let feilet = exit.code != Some(0);
        return (t.fra_nerdr && feilet && !stoppet).then(|| Agent::Avsluttet { mappe: t.mappe.clone(), exit: exit.clone() });
    }
    match () {
        _ if t.claude && t.status.is_none() && t.fra_nerdr => Some(Agent::Starter { mappe: t.mappe.clone() }),
        _ if t.claude => Some(Agent::Claude(t.claude(samtale))),
        _ => None,
    }
}

/// Kort for sesjoner nerdr har startet der ingen terminal har et kort, men et
/// program kjører i en av dem. Kortet står på den første.
pub fn rest(terminaler: &[Terminal], agenter: &HashMap<String, Agent>, stoppet: &HashSet<String>) -> Vec<(String, Agent)> {
    let mut sett: HashSet<&str> = HashSet::new();
    let har_kort = |sesjon: &str| terminaler.iter().any(|t| t.sesjon == sesjon && agenter.contains_key(&t.id));
    let mut ut = Vec::new();
    for t in terminaler.iter().filter(|t| t.fra_nerdr && t.kjører_program() && !stoppet.contains(&t.id)) {
        if !har_kort(&t.sesjon) && sett.insert(&t.sesjon) {
            ut.push((t.id.clone(), Agent::Rest { mappe: t.mappe.clone(), program: t.fanenavn().to_string() }));
        }
    }
    ut
}

/// Det kortet sier når programmet er borte.
pub fn avsluttet(exit: &Exit) -> String {
    match (exit.code, exit.signal) {
        (Some(kode), _) => format!("avsluttet, kode {kode}"),
        (None, Some(signal)) => format!("avsluttet, signal {signal}"),
        (None, None) => "avsluttet".into(),
    }
}

#[cfg(test)]
mod tester {
    use super::*;
    use nerdr_core_protocol::terminal::{State, Status};
    use nerdr_kjerne::register::Tilstand;

    fn claude(mappe: Option<&str>) -> Agent {
        Agent::Claude(Claude { tilstand: Some(Tilstand::Jobber), endret: 5, mappe: mappe.map(PathBuf::from), samtale: None })
    }

    fn fra_nerdr(id: &str) -> Terminal {
        Terminal { fra_nerdr: true, claude: true, ..crate::tester::terminal(id) }
    }

    fn med_status(mut t: Terminal) -> Terminal {
        t.status = Some(Status { state: State::Idle, kind: None, message: None, title: None, app: Some("claude-code".into()), changed: 1 });
        t
    }

    #[test]
    fn merket_følger_typen() {
        let starter = Agent::Starter { mappe: "/a".into() };
        let avsluttet = Agent::Avsluttet { mappe: "/a".into(), exit: Exit { code: Some(127), signal: None } };
        assert_eq!(starter.merke(0), Merke::Starter);
        assert_eq!(avsluttet.merke(0), Merke::Sett);
        assert_eq!(claude(None).merke(0), Merke::Jobber);
    }

    #[test]
    fn mappa_og_tiden_kommer_fra_riktig_sted() {
        assert_eq!(claude(Some("/b")).mappe(), Some(Path::new("/b")));
        assert_eq!(claude(None).mappe(), None);
        assert_eq!(claude(None).endret(), Some(5));
        let starter = Agent::Starter { mappe: "/a".into() };
        assert_eq!((starter.mappe(), starter.endret()), (Some(Path::new("/a")), None));
    }

    #[test]
    fn en_claude_uten_status_starter_og_med_status_er_den_en_claude() {
        assert!(matches!(agent(&fra_nerdr("t1"), None, false), Some(Agent::Starter { .. })));
        assert!(matches!(agent(&med_status(fra_nerdr("t1")), None, false), Some(Agent::Claude(_))));
    }

    #[test]
    fn status_fra_claude_code_er_nok_uten_etikett() {
        let mut t = med_status(crate::tester::terminal("t1"));
        t.claude = true;
        assert!(matches!(agent(&t, None, false), Some(Agent::Claude(_))));
        assert!(agent(&crate::tester::terminal("t2"), None, false).is_none());
    }

    #[test]
    fn et_program_i_en_sesjon_uten_claude_får_kort() {
        let med_program = |id: &str, sesjon: &str, program: &str| {
            let mut t = Terminal { sesjon: sesjon.into(), fra_nerdr: true, ..crate::tester::terminal(id) };
            t.forgrunn = program.into();
            t
        };
        let skall = med_program("t2", "a", "zsh");
        let vim = med_program("t3", "a", "nvim");
        let ingen = HashMap::new();
        let ut = rest(&[skall.clone(), vim.clone()], &ingen, &HashSet::new());
        assert!(matches!(&ut[..], [(id, Agent::Rest { program, .. })] if id == "t3" && program == "nvim"));

        let mut med_kort = HashMap::new();
        med_kort.insert("t1".to_string(), Agent::Starter { mappe: "/a".into() });
        let claude = Terminal { sesjon: "a".into(), ..crate::tester::terminal("t1") };
        assert!(rest(&[claude, skall, vim.clone()], &med_kort, &HashSet::new()).is_empty(), "sesjonen har et kort");
        assert!(rest(std::slice::from_ref(&vim), &ingen, &HashSet::from(["t3".to_string()])).is_empty(), "stoppet");
        let utenfra = Terminal { fra_nerdr: false, ..vim };
        assert!(rest(&[utenfra], &ingen, &HashSet::new()).is_empty(), "ikke nerdr sin");
    }

    #[test]
    fn avsluttet_med_feil_står_som_kort_og_kode_null_ryddes() {
        let med_exit = |code, signal| Terminal { avsluttet: Some(Exit { code, signal }), ..fra_nerdr("t1") };
        let kort = agent(&med_exit(Some(127), None), None, false).unwrap();
        assert!(matches!(&kort, Agent::Avsluttet { exit, .. } if avsluttet(exit) == "avsluttet, kode 127"));
        assert!(agent(&med_exit(None, Some(9)), None, false).is_some());
        assert!(agent(&med_exit(Some(0), None), None, false).is_none());
        assert!(agent(&med_exit(Some(127), None), None, true).is_none(), "stoppet av nerdr");
        let utenfra = Terminal { fra_nerdr: false, ..med_exit(Some(1), None) };
        assert!(agent(&utenfra, None, false).is_none(), "ikke nerdr sin å rydde");
    }
}
