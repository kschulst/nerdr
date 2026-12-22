use nerdr_core_protocol::ErrorKind;
use nerdr_core_protocol::session::Session;
use nerdr_core_protocol::terminal::{Process, State};
use serde_json::json;

use super::{Prøve, kjerne_terminal, nerdr_claude, sesjon_id};
use crate::Fokus;
use nerdr_client::agent::Agent;
use crate::popup::Popup;

/// En Claude i sesjonen «a», og et skall i samme sesjon.
fn med_fane() -> Prøve {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    let mut skall = kjerne_terminal("t2");
    skall.session = sesjon_id("a");
    skall.labels.insert("nerdr.startet".into(), "1".into());
    skall.foreground = Some(Process { pid: 1, name: "zsh".into() });
    p.start_terminal(skall);
    p.status("t1", Some(super::status(State::Idle, 1)));
    p.skjerm();
    p.kalt();
    p
}

fn nytt_navn(p: &mut Prøve, navn: &str) {
    p.tast("C-b");
    p.tast("$");
    p.tast_med(ratatui::crossterm::event::KeyCode::Char('u'), ratatui::crossterm::event::KeyModifiers::CONTROL);
    p.lim_inn(navn);
    p.tast("Enter");
}

fn feil(p: &Prøve) -> Option<&str> {
    match &p.app.popup {
        Some(Popup::Navn(n)) => n.feil.as_deref(),
        _ => None,
    }
}

#[test]
fn fanene_er_sesjonen_etter_id_også_etter_nytt_navn() {
    let mut p = med_fane();
    let faner = |p: &Prøve| p.app.faner().iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(faner(&p), ["t1", "t2"]);
    p.varsel("events.session", Session { id: sesjon_id("a"), name: "b".into() });
    assert_eq!(faner(&p), ["t1", "t2"]);
    assert!(p.app.roster.terminals().iter().all(|t| t.session_name == "b"));
}

#[test]
fn navnet_står_på_kortet_uten_oppgave_og_foran_fanene() {
    let mut p = med_fane();
    let skjerm = p.skjerm();
    assert!(skjerm[0].contains("│  a  ○  claude"), "{}", skjerm[0]);
    assert!(skjerm.iter().any(|l| l.starts_with("│ a ")), "{skjerm:#?}");

    p.varsel("events.session", Session { id: sesjon_id("a"), name: "ny-tittel".into() });
    let skjerm = p.skjerm();
    assert!(skjerm.iter().filter(|l| l.contains("ny-tittel")).count() >= 2, "på kortet og i fanelinja: {skjerm:?}");
}

#[test]
fn en_sesjon_som_er_borte_glemmes() {
    let mut p = med_fane();
    p.fjern("t1");
    p.fjern("t2");
    p.varsel("events.session_removed", json!({ "id": sesjon_id("a") }));
    assert!(p.app.roster.sessions().is_empty());
}

#[test]
fn dollar_gir_sesjonen_nytt_navn_og_et_navn_som_er_tatt_holder_feltet_åpent() {
    let mut p = med_fane();
    p.tast("Enter");
    nytt_navn(&mut p, "annen");
    let kall = p.kalt();
    let (metode, params) = kall.iter().find(|(m, _)| *m == "session.rename").expect("rename");
    assert_eq!((*metode, params), ("session.rename", &json!({ "id": sesjon_id("a"), "name": "annen" })));

    p.feil_med("session.rename", ErrorKind::NameTaken, "name taken");
    assert_eq!(feil(&p), Some("en annen sesjon heter «annen»"));
    assert!(p.skjerm().iter().any(|l| l.contains("en annen sesjon heter «annen»")));
    p.tast("2");
    assert_eq!(feil(&p), None, "feilen er borte når du skriver");

    p.tast("Enter");
    p.svar_på("session.rename", json!({ "id": sesjon_id("a"), "name": "annen2" }));
    assert!(p.app.popup.is_none());
    assert_eq!(p.app.roster.terminals()[0].session_name, "annen2");
    assert!(p.app.fokus == Fokus::Pane, "du er der du var");
    let merket: Vec<_> = p.kalt().into_iter().filter(|(m, _)| *m == "terminal.label").map(|(_, params)| params).collect();
    for id in ["t1", "t2"] {
        assert!(merket.iter().any(|v| v["id"] == id && v["set"]["nerdr.navngitt"] == "1"), "{id}: {merket:?}");
    }
}

#[test]
fn feltet_starter_med_navnet_og_et_tomt_navn_sendes_ikke() {
    let mut p = med_fane();
    p.tast("C-b");
    p.tast("$");
    assert!(matches!(&p.app.popup, Some(Popup::Navn(n)) if n.felt.søk == "a" && n.sesjon == *sesjon_id("a")));
    p.tast_med(ratatui::crossterm::event::KeyCode::Char('u'), ratatui::crossterm::event::KeyModifiers::CONTROL);
    p.tast("Enter");
    assert_eq!(feil(&p), Some("navnet kan ikke være tomt"));
    assert!(p.kalt().iter().all(|(m, _)| *m != "session.rename"));
    p.tast("Esc");
    assert!(p.app.popup.is_none());
}

#[test]
fn fra_lista_er_det_kortet_pekeren_står_på() {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    p.start("t3", "b");
    p.skjerm();
    let andre = p.app.i_rekkefølge()[1].clone();
    p.app.peker = Some(andre.id.clone());
    p.tast("C-b");
    p.tast("$");
    assert!(matches!(&p.app.popup, Some(Popup::Navn(n)) if n.sesjon == andre.session));
}

#[test]
fn nytt_navn_finnes_bak_kolon() {
    let mut p = med_fane();
    p.tast("C-b");
    p.tast(":");
    p.lim_inn("nytt navn");
    p.tast("Enter");
    assert!(matches!(&p.app.popup, Some(Popup::Navn(_))));
}

#[test]
fn en_som_starter_viser_tittelen_og_starter_ikke_for_alltid() {
    let mut p = Prøve::ny();
    let mut t = nerdr_claude("t1");
    t.title = "✳ Fiks testene".into();
    p.start_terminal(t);
    let skjerm = p.skjerm();
    assert!(skjerm.iter().any(|l| l.contains("Fiks testene")) && skjerm.iter().any(|l| l.contains("starter …")), "{skjerm:?}");

    // Tiden går uten at kjernen melder noe.
    p.app.klokke = || nerdr_client::time::Timestamp::from_millis(u64::MAX / 2);
    assert!(p.app.tikk());
    assert!(matches!(p.app.agenter["t1"], Agent::Claude(_)));
    assert!(!p.skjerm().iter().any(|l| l.contains("starter …")));
}
