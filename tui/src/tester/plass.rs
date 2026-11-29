use nerdr_core_protocol::terminal::State;
use serde_json::json;

use super::{Prøve, for_lenge_siden, kjerne_terminal, status};
use crate::grupper::Del;
use nerdr_kjerne::merke::Merke;

/// To Claude-er, `t1` jobber og `t2` er klar.
fn to() -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", State::Working);
    p.claude("t2", State::Idle);
    p
}

fn del(p: &Prøve, id: &str) -> Del {
    let t = p.app.agent_terminaler.iter().find(|x| x.id == id).unwrap();
    p.app.plass(t).unwrap().del
}

#[test]
fn kortet_du_er_inne_i_blir_ikke_ledig_før_du_er_ute() {
    let mut p = to();
    p.tast("Enter");
    p.claude("t1", State::Idle);
    assert_eq!(del(&p, "t1"), Del::Aktive);

    p.tast("C-b");
    p.tast("w");
    // Kjernen har ikke meldt noe siden du gikk ut, og tilstanden kan være
    // eldre enn prompten du sendte.
    assert_eq!(del(&p, "t1"), Del::Aktive);
    p.app.forlatt.as_mut().unwrap().2 = for_lenge_siden(std::time::Duration::from_secs(3));
    assert!(p.app.tikk());
    assert_eq!(del(&p, "t1"), Del::Ledige);
}

#[test]
fn forlatt_holder_plassen_til_kjernen_melder_noe_om_den() {
    let mut p = to();
    p.tast("Enter");
    p.tast("C-b");
    p.tast("w");
    assert!(p.app.forlatt.is_some());
    p.claude("t2", State::Working);
    assert!(p.app.forlatt.is_some(), "en annen terminal gjør ingenting");
    p.status("t1", Some(status(State::Working, 2)));
    assert!(p.app.forlatt.is_none());
}

#[test]
fn ny_claude_regnes_som_sett_og_husket_som_etikett() {
    let mut p = Prøve::ny();
    p.kalt();
    p.claude("t2", State::Idle);
    let kall = p.kalt();
    let (metode, params) = &kall[0];
    assert_eq!(*metode, "terminal.label");
    assert_eq!(params["id"], "t2");
    assert!(params["set"]["nerdr.sett"].as_str().unwrap().parse::<u64>().is_ok());
    assert_eq!(del(&p, "t2"), Del::Ledige);
}

#[test]
fn størst_av_tiden_i_nerdr_og_i_kjernen_vinner() {
    let mut p = to();
    let nå = p.app.sett["t1"];
    p.varsel("events.labels", json!({ "id": "t1", "labels": { "nerdr.sett": (nå + 1000).to_string() } }));
    assert_eq!(p.app.sett["t1"], nå + 1000);
    p.varsel("events.labels", json!({ "id": "t1", "labels": { "nerdr.sett": "5" } }));
    assert_eq!(p.app.sett["t1"], nå + 1000);
}

#[test]
fn etter_omstart_er_bare_det_som_ble_ferdig_etter_sist_sett_ulest() {
    let mut p = Prøve::uten_svar();
    for (id, endret) in [("t1", 500), ("t2", 2000)] {
        let mut t = kjerne_terminal(id);
        t.labels.insert("nerdr.sett".into(), "1000".into());
        t.status = Some(status(State::Done, endret));
        p.kjerne.push(t);
    }
    p.lista();
    let merke = |id: &str| p.app.merke(p.app.agent_terminaler.iter().find(|t| t.id == id).unwrap());
    assert_eq!(merke("t1"), Some(Merke::Sett));
    assert_eq!(merke("t2"), Some(Merke::Ulest));
    assert!(p.kalt().iter().all(|(m, _)| *m != "terminal.label"), "ingen ny tid er skrevet");
}

#[test]
fn en_ny_ulest_havner_øverst_blant_de_aktive() {
    let mut p = to();
    p.claude("t2", State::Idle);
    let nå = crate::nå_ms();
    p.claude_ved("t2", State::Idle, nå + 5000);
    p.tast("Enter");
    p.tast("C-b");
    p.tast("w");
    p.app.forlatt.as_mut().unwrap().2 = for_lenge_siden(std::time::Duration::from_secs(3));
    p.app.tikk();
    p.claude_ved("t1", State::Idle, nå + 9000);
    assert_eq!(p.app.rader().iter().filter_map(|r| match r {
        crate::grupper::Rad::Pane(t, _) => Some(t.id.as_str()),
        _ => None,
    }).next(), Some("t1"));
}

#[test]
fn et_lavt_vindu_tegnes_uten_å_dø() {
    for (b, h) in [(40, 4), (10, 3), (40, 1), (1, 1), (120, 2), (3, 40)] {
        let mut p = to();
        p.skjerm_med(b, h);
        p.tast("Enter");
        p.skjerm_med(b, h);
        p.tast("C-b");
        p.skjerm_med(b, h);
        p.tast("?");
        p.skjerm_med(b, h);
    }
}

#[test]
fn et_vindu_som_krymper_tegnes_uten_å_dø() {
    let mut p = to();
    p.tast("Enter");
    for (b, h) in [(120, 40), (60, 10), (40, 4), (40, 1), (120, 40)] {
        p.skjerm_med(b, h);
    }
}
