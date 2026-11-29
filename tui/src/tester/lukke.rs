use nerdr_core_protocol::terminal::State;
use serde_json::json;

use super::Prøve;

fn med_claude() -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.kalt();
    p
}

fn lukk(p: &mut Prøve) {
    let t = p.app.agent_terminaler[0].clone();
    p.app.lukk_sesjon(&t);
}

#[test]
fn spørsmålet_nevner_oppgaven_og_stopper_terminalen() {
    let mut p = med_claude();
    p.varsel("events.title", json!({ "id": "t1", "title": "✳ Lukk meg" }));
    lukk(&mut p);
    let spørsmål = p.app.spørsmål().unwrap();
    assert_eq!(spørsmål.hva, "«Lukk meg».");
    assert_eq!(super::stoppes(&p), Some(vec!["t1".to_string()]));
}

#[test]
fn bare_y_stopper_terminalen() {
    let mut p = med_claude();
    lukk(&mut p);
    p.tast("n");
    assert!(p.kalt().is_empty() && p.app.spørsmål().is_none());

    lukk(&mut p);
    p.tast("y");
    assert_eq!(p.kalt(), [("terminal.stop", json!({ "id": "t1" }))]);
}

#[test]
fn kortet_forsvinner_når_kjernen_har_fjernet_terminalen() {
    let mut p = med_claude();
    lukk(&mut p);
    p.tast("y");
    p.fjern("t1");
    assert!(p.app.agent_terminaler.is_empty());
    assert!(p.skjerm().iter().all(|l| !l.contains("t1")));
}
