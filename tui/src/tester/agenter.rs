use nerdr_core_protocol::terminal::State;
use nerdr_client::agent::Badge;
use serde_json::json;

use super::{Prøve, status};
use nerdr_client::agent::Agent;

/// `t1` er en Claude nerdr nettopp har startet, uten status.
fn starter() -> Prøve {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    p
}

fn merke(p: &Prøve, id: &str) -> Option<Badge> {
    let t = p.app.agent_terminaler.iter().find(|t| t.id == id)?;
    p.app.merke(t)
}

fn exited(p: &mut Prøve, id: &str, exit: serde_json::Value) {
    p.varsel("events.exited", json!({ "id": id, "exit": exit }));
}

#[test]
fn en_som_starter_har_kort_til_den_melder_status() {
    let mut p = starter();
    assert_eq!(merke(&p, "t1"), Some(Badge::Starting));
    assert!(p.skjerm().iter().any(|l| l.contains("starter …")));

    p.status("t1", Some(status(State::Working, 1)));
    assert_eq!(merke(&p, "t1"), Some(Badge::Working));
    assert!(!p.skjerm().iter().any(|l| l.contains("starter …")));
}

#[test]
fn en_terminal_med_status_fra_claude_code_er_en_claude_uten_etiketter() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    assert!(matches!(p.app.agenter.get("t1"), Some(Agent::Claude(_))));
    p.start_terminal(super::kjerne_terminal("t2"));
    assert!(!p.app.agenter.contains_key("t2"));
}

#[test]
fn avsluttet_uten_feil_stoppes_og_får_ikke_kort() {
    let mut p = starter();
    p.skjerm();
    p.kalt();
    exited(&mut p, "t1", json!({ "code": 0 }));
    assert_eq!(p.kalt(), [("terminal.stop", json!({ "id": "t1" }))]);
    assert_eq!(merke(&p, "t1"), None);
    exited(&mut p, "t1", json!({ "code": 0 }));
    assert!(p.kalt().is_empty(), "stoppes bare én gang");
}

#[test]
fn avsluttet_med_feil_står_som_kort_til_det_lukkes() {
    let mut p = starter();
    p.skjerm();
    p.kalt();
    exited(&mut p, "t1", json!({ "code": 127 }));
    assert!(p.kalt().is_empty());
    assert_eq!(merke(&p, "t1"), Some(Badge::Seen));
    assert!(p.skjerm().iter().any(|l| l.contains("avsluttet, kode 127")));

    let t = p.app.agent_terminaler[0].clone();
    p.app.lukk_sesjon(&t);
    assert_eq!(p.kalt(), [("terminal.stop", json!({ "id": "t1" }))]);
    // Signalet fra stoppet gir ikke et nytt kort, og `removed` tar terminalen bort.
    exited(&mut p, "t1", json!({ "signal": 15 }));
    assert_eq!(merke(&p, "t1"), None);
    p.fjern("t1");
    assert!(p.app.roster.terminals().is_empty() && p.app.stoppet.is_empty());
}

#[test]
fn en_terminal_som_ikke_er_fra_nerdr_ryddes_aldri() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.skjerm();
    p.kalt();
    exited(&mut p, "t1", json!({ "code": 0 }));
    assert!(p.kalt().is_empty());
}
