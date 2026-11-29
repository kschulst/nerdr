//! Terminaler nerdr har startet, som ikke har mer å vise: der Claude avsluttet
//! uten feil, og sesjoner der bare skall står igjen.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use nerdr_kjerne::terminaler::Terminal;

/// Så lenge må sesjonen ha vært uten annet enn skall, så et program som akkurat
/// er avsluttet i en fane, ikke tar sesjonen med seg.
pub const BARE_SKALL_LENGE: Duration = Duration::from_secs(10);

/// Terminalene som skal stoppes. `siden` holder når hver sesjon ble stående
/// med bare skall, og må følge med fra kall til kall.
pub fn ryddes(
    terminaler: &[Terminal],
    stoppet: &HashSet<String>,
    siden: &mut HashMap<String, Instant>,
    nå: Instant,
) -> Vec<String> {
    let mut bare_skall: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut annet: HashSet<&str> = HashSet::new();
    let mut ut = Vec::new();
    for t in terminaler.iter().filter(|t| t.fra_nerdr && !stoppet.contains(&t.id)) {
        // En med feil har et kort.
        let skall = t.avsluttet.is_none() && !t.claude && !t.kjører_program();
        match skall {
            true => bare_skall.entry(&t.sesjon).or_default().push(&t.id),
            false if t.avsluttet.as_ref().is_some_and(|e| e.code == Some(0)) => ut.push(t.id.clone()),
            false => {
                annet.insert(&t.sesjon);
            }
        }
    }
    bare_skall.retain(|sesjon, _| !annet.contains(sesjon));
    siden.retain(|sesjon, _| bare_skall.contains_key(sesjon.as_str()));
    for (sesjon, ider) in bare_skall {
        let fra = *siden.entry(sesjon.to_string()).or_insert(nå);
        if nå.duration_since(fra) >= BARE_SKALL_LENGE {
            ut.extend(ider.into_iter().map(String::from));
        }
    }
    ut.sort();
    ut
}

#[cfg(test)]
mod tester {
    use super::*;
    use nerdr_core_protocol::terminal::Exit;

    fn t(id: &str, sesjon: &str, forgrunn: &str) -> Terminal {
        Terminal { sesjon: sesjon.into(), fra_nerdr: true, forgrunn: forgrunn.into(), ..crate::tester::terminal(id) }
    }

    fn claude(id: &str, sesjon: &str) -> Terminal {
        Terminal { claude: true, ..t(id, sesjon, "zsh") }
    }

    fn kjør(terminaler: &[Terminal], siden: &mut HashMap<String, Instant>, etter: u64, start: Instant) -> Vec<String> {
        ryddes(terminaler, &HashSet::new(), siden, start + Duration::from_secs(etter))
    }

    #[test]
    fn bare_skall_i_ti_sekunder_stopper_hele_sesjonen() {
        let start = Instant::now();
        let mut siden = HashMap::new();
        let skall = [t("t2", "a", "zsh"), t("t3", "a", "-bash")];
        assert!(kjør(&skall, &mut siden, 0, start).is_empty());
        assert!(kjør(&skall, &mut siden, 9, start).is_empty());
        assert_eq!(kjør(&skall, &mut siden, 10, start), ["t2", "t3"]);
    }

    #[test]
    fn et_program_eller_en_claude_holder_sesjonen_i_live_og_nullstiller_tiden() {
        let start = Instant::now();
        let mut siden = HashMap::new();
        let skall = [t("t2", "a", "zsh")];
        kjør(&skall, &mut siden, 0, start);
        let med_program = [t("t2", "a", "zsh"), t("t3", "a", "nvim")];
        assert!(kjør(&med_program, &mut siden, 8, start).is_empty() && siden.is_empty());
        assert!(kjør(&skall, &mut siden, 12, start).is_empty(), "tiden starter på nytt");
        let med_claude = [claude("t1", "a"), t("t2", "a", "zsh")];
        assert!(kjør(&med_claude, &mut siden, 40, start).is_empty());
    }

    #[test]
    fn en_sesjon_med_feil_og_sesjoner_utenfra_rørs_ikke() {
        let start = Instant::now();
        let mut siden = HashMap::new();
        let feilet = Terminal { avsluttet: Some(Exit { code: Some(1), signal: None }), ..claude("t1", "a") };
        let ok = Terminal { avsluttet: Some(Exit { code: Some(0), signal: None }), ..claude("t4", "b") };
        let utenfra = Terminal { fra_nerdr: false, ..t("t9", "c", "zsh") };
        let alle = [feilet, t("t2", "a", "zsh"), ok, t("t3", "b", "zsh"), utenfra];
        kjør(&alle, &mut siden, 0, start);
        assert_eq!(kjør(&alle, &mut siden, 60, start), ["t3", "t4"], "Claude endte uten feil, så den og skallet ryddes");
    }

    #[test]
    fn stoppet_er_ikke_med() {
        let start = Instant::now();
        let mut siden = HashMap::new();
        let skall = [t("t2", "a", "zsh")];
        let stoppet = HashSet::from(["t2".to_string()]);
        assert!(ryddes(&skall, &stoppet, &mut siden, start + BARE_SKALL_LENGE).is_empty());
    }
}
