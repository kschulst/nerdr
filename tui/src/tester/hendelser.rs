use std::path::PathBuf;

use nerdr_core_protocol::terminal::{Process, State};
use serde_json::json;

use super::{Prøve, nerdr_claude, sesjon_id, status};
use crate::Fokus;
use nerdr_client::agent::Agent;

fn valgt_sesjon(p: &Prøve) -> Option<&str> {
    let id = p.app.valgt.as_ref()?;
    p.app.roster.terminals().iter().find(|t| &t.id == id).map(|t| t.session.as_str())
}

fn skjerm(id: &str, tekst: &str) -> serde_json::Value {
    json!({ "id": id, "full": true, "cols": 80, "rows": 2, "lines": [{ "y": 0, "runs": [{ "text": tekst }] }] })
}

#[test]
fn started_før_svaret_på_start_gir_én_terminal_og_går_inn_i_den() {
    let mut p = Prøve::ny();
    p.skjerm();
    p.kalt();
    p.app.start_claude(PathBuf::from("/finnes/ikke/api"), None);
    let kall = p.kalt();
    assert_eq!(kall[0].0, "terminal.start");
    assert_eq!(kall[0].1["session_name"], "api");
    assert_eq!(kall[0].1["labels"], json!({ "nerdr.startet": "1", "nerdr.claude": "1" }));
    assert_eq!(kall[0].1["env"]["PATH"].as_str(), std::env::var("PATH").ok().as_deref());
    // Visningen er 120 minus lista, under fanene.
    assert_eq!((kall[0].1["cols"].as_u64(), kall[0].1["rows"].as_u64()), (Some(84), Some(38)));

    p.start("t1", "api");
    p.svar_på("terminal.start", json!(p.kjerne[0]));
    assert_eq!(p.app.roster.terminals().len(), 1);
    assert_eq!(p.app.vist.as_ref().map(|i| i.as_str()), Some("t1"));
    assert!(p.app.fokus == Fokus::Pane);
}

#[test]
fn svaret_på_start_før_started_gir_også_én_terminal() {
    let mut p = Prøve::ny();
    p.app.start_claude(PathBuf::from("/finnes/ikke/api"), None);
    let mut t = nerdr_claude("t1");
    t.session = sesjon_id("api");
    p.svar_på("terminal.start", json!(t));
    assert!(p.app.agenter.contains_key("t1"));
    p.start_terminal(t);
    assert_eq!(p.app.roster.terminals().len(), 1);
    assert_eq!(p.app.vist.as_ref().map(|i| i.as_str()), Some("t1"));
}

#[test]
fn kjernen_og_ikke_nerdr_gjør_et_sesjonsnavn_som_er_tatt_unikt() {
    let mut p = Prøve::ny();
    p.start("t1", "api");
    p.kalt();
    p.app.start_claude(PathBuf::from("/finnes/ikke/api"), Some("abc"));
    let kall = p.kalt();
    assert_eq!(kall[0].1["session_name"], "api");
    assert!(kall[0].1.get("session").is_none());
    assert!(kall[0].1["command"].to_string().contains("--resume"));
}

#[test]
fn en_feil_fra_kjernen_vises_som_beskjed() {
    let mut p = Prøve::ny();
    p.app.start_claude(PathBuf::from("/finnes/ikke/api"), None);
    p.feil_med("terminal.start", nerdr_core_protocol::ErrorKind::NotFound, "fant ikke claude");
    assert_eq!(p.app.beskjed.as_ref().map(|(t, _)| t.as_str()), Some("fant ikke claude"));
}

#[test]
fn forgrunnen_slår_opp_samtalen_på_nytt() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    assert!(p.app.roster.registered(&"t1".into()).is_none());
    p.samtale(99, "abc", 7);
    p.endre("t1", |_| ());
    p.varsel("events.foreground", json!({ "id": "t1", "foreground": Process { pid: 99, name: "claude".into() } }));
    assert_eq!(p.app.roster.registered(&"t1".into()).map(|r| r.conversation.as_str()), Some("abc"));
    assert!(matches!(&p.app.agenter["t1"], Agent::Claude(c) if c.conversation.as_ref().is_some_and(|id| id == "abc")));
}

#[test]
fn etikettene_gir_sett_og_om_nerdr_startet_den() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.varsel("events.labels", json!({ "id": "t1", "labels": { "nerdr.sett": "123", "nerdr.startet": "1" } }));
    let t = &p.app.roster.terminals()[0];
    assert_eq!((t.labels.seen.map(|s| s.millis()), t.labels.by_nerdr), (Some(123), true));
}

#[test]
fn tittelen_blir_oppgaven_på_kortet() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.varsel("events.title", json!({ "id": "t1", "title": "✳ Fiks testene" }));
    assert!(p.skjerm().iter().any(|l| l.contains("Fiks testene")));
}

#[test]
fn den_valgte_kobles_til_som_control_og_byttet_kobler_fra_den_forrige() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.claude("t2", State::Working);
    let kall = p.kalt();
    let attach: Vec<_> = kall.iter().filter(|(m, _)| m.ends_with("tach")).collect();
    assert_eq!(attach.len(), 1);
    assert_eq!(attach[0].1, json!({ "id": "t1", "role": "control" }));

    // t2 jobber og står over t1, som er ledig.
    p.app.bla(-1);
    assert_eq!(
        p.kalt().into_iter().filter(|(m, _)| m.ends_with("tach")).collect::<Vec<_>>(),
        [("terminal.detach", json!({ "id": "t1" })), ("terminal.attach", json!({ "id": "t2", "role": "control" }))]
    );
    // Tilbake til t1 kobles det til på nytt, så kjernen sender hele skjermen.
    p.app.bla(1);
    assert_eq!(
        p.kalt().into_iter().filter(|(m, _)| m.ends_with("tach")).collect::<Vec<_>>(),
        [("terminal.detach", json!({ "id": "t2" })), ("terminal.attach", json!({ "id": "t1", "role": "control" }))]
    );
}

#[test]
fn skjermen_til_den_som_vises_tegnes_og_andre_hoppes_over() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Working);
    p.claude("t2", State::Idle);
    assert_eq!(p.app.vist.as_ref().map(|i| i.as_str()), Some("t1"));
    assert!(!p.varsel("terminal.screen", skjerm("t2", "annen")), "ikke koblet til");
    assert!(p.varsel("terminal.screen", skjerm("t1", "hei fra claude")));
    assert_eq!(p.app.aktiv_pane.skjerm.rows[0].runs[0].text, "hei fra claude");
    assert!(p.skjerm().iter().any(|l| l.contains("hei fra claude")));
    // Byttes terminal, er skjermen til den forrige borte til den nye sender sin.
    p.app.bla(1);
    assert!(p.app.aktiv_pane.skjerm.rows.is_empty());
    assert!(p.varsel("terminal.screen", skjerm("t2", "annen")));
    assert!(!p.varsel("terminal.screen", skjerm("t1", "hei fra claude")), "den er koblet fra");
}

#[test]
fn den_valgte_som_forsvinner_gir_plassen_til_neste() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Working);
    p.claude("t2", State::Idle);
    assert_eq!(p.app.vist.as_ref().map(|i| i.as_str()), Some("t1"));
    p.kalt();
    p.fjern("t1");
    assert_eq!(p.app.valgt.as_ref().map(|i| i.as_str()), Some("t2"));
    assert_eq!(
        p.kalt(),
        [
            ("terminal.attach", json!({ "id": "t2", "role": "control" })),
            ("terminal.input", json!({ "id": "t2", "events": [{ "type": "focus", "focused": true }] })),
        ]
    );
    p.fjern("t2");
    assert!(p.app.valgt.is_none() && p.app.vist.is_none());
}

#[test]
fn en_status_som_forsvinner_gir_en_uten_status() {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    p.status("t1", Some(status(State::Idle, 1)));
    p.status("t1", None);
    assert!(matches!(p.app.agenter.get("t1"), Some(Agent::Starting)));
}

#[test]
fn parentesene_hopper_over_kort_i_samme_sesjon() {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    p.start("t2", "a");
    p.start("t3", "b");
    let rekkefølge: Vec<(String, String)> =
        p.app.i_rekkefølge().into_iter().map(|t| (t.id.to_string(), t.session.to_string())).collect();
    let første = &rekkefølge[0].1;
    let andre = rekkefølge.iter().find(|(_, s)| s != første).expect("to sesjoner");
    assert_eq!(valgt_sesjon(&p), Some(første.as_str()));

    p.app.bla(1);
    assert_eq!(valgt_sesjon(&p), Some(andre.1.as_str()), "forbi alle kortene i første sesjon");
    p.app.bla(1);
    assert_eq!(valgt_sesjon(&p), Some(andre.1.as_str()), "stopper ved enden");
    p.app.bla(-1);
    assert_eq!(valgt_sesjon(&p), Some(første.as_str()));
}
