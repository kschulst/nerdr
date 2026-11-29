use nerdr_core_protocol::terminal::{self as kjernen, Process};
use nerdr_kjerne::terminaler::STARTET;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;

use super::{Prøve, kjerne_terminal, sesjon_id, stoppes};
use crate::agent::Agent;
use crate::{Fokus, tester};

/// En skallterminal i sesjonen, som `c` lager den.
fn fane(id: &str, sesjon: &str, program: &str) -> kjernen::Terminal {
    let mut t = kjerne_terminal(id);
    t.session = sesjon_id(sesjon);
    t.labels = BTreeMap::from([(STARTET.into(), "1".into())]);
    t.foreground = Some(Process { pid: 1, name: program.into() });
    t
}

fn med_claude() -> Prøve {
    let mut p = Prøve::ny();
    p.start("t1", "a");
    p.skjerm();
    p.kalt();
    p
}

fn navn(p: &Prøve) -> Vec<(String, String)> {
    p.app.faner().iter().map(|t| (t.id.clone(), t.fanenavn().to_string())).collect()
}

#[test]
fn fanene_står_etter_id_og_heter_programmet_bortsett_fra_claude() {
    let mut p = med_claude();
    p.start_terminal(fane("t10", "a", "-zsh"));
    p.start_terminal(fane("t3", "a", "nvim"));
    p.start_terminal(fane("t4", "b", "zsh"));
    let ventet = [("t1", "claude"), ("t3", "nvim"), ("t10", "zsh")];
    assert_eq!(navn(&p), ventet.map(|(a, b)| (a.to_string(), b.to_string())));
}

#[test]
fn c_starter_et_skall_i_mappa_og_sesjonen_og_går_inn_i_det() {
    let mut p = med_claude();
    p.tast("C-b");
    p.tast("c");
    let kall = p.kalt();
    let (metode, params) = &kall[0];
    assert_eq!(*metode, "terminal.start");
    assert_eq!(params["cwd"], "/finnes/ikke/t1");
    assert_eq!(params["labels"], json!({ "nerdr.startet": "1" }));
    assert_eq!(params["session"], sesjon_id("a"));
    assert!(params.get("session_name").is_none());
    assert_eq!(params["env"]["PATH"].as_str(), std::env::var("PATH").ok().as_deref());
    assert_eq!(params["command"][1], "-l");

    p.svar_på("terminal.start", json!(fane("t2", "a", "zsh")));
    assert_eq!(p.app.vist.as_deref(), Some("t2"));
    assert!(p.app.fokus == Fokus::Pane);
    assert_eq!(p.app.valgt.as_ref().map(|t| t.id.as_str()), Some("t1"), "kortet er fortsatt Claude-en");
    assert!(p.kalt().iter().any(|(m, k)| *m == "terminal.attach" && k["id"] == "t2"));
}

#[test]
fn fra_lista_går_du_inn_i_claude_fanen() {
    let mut p = med_claude();
    p.start_terminal(fane("t2", "a", "zsh"));
    p.app.vis_fane("t2".into());
    p.app.bytt_fokus(Fokus::Liste);
    p.tast("Enter");
    assert_eq!(p.app.vist.as_deref(), Some("t1"));
}

#[test]
fn og_på_den_siste_fanen_stopper_sesjonen_og_kortet_forsvinner() {
    let mut p = med_claude();
    p.tast("C-b");
    p.tast("&");
    assert_eq!(p.app.spørsmål().unwrap().spørsmål, "lukke sesjonen?");
    p.tast("y");
    assert_eq!(p.kalt().iter().filter(|(m, _)| *m == "terminal.stop").count(), 1);
    p.fjern("t1");
    assert!(p.app.agent_terminaler.is_empty());
}

#[test]
fn og_på_en_fane_blant_flere_stopper_bare_den() {
    let mut p = med_claude();
    p.start_terminal(fane("t2", "a", "zsh"));
    p.app.vis_fane("t2".into());
    p.tast("C-b");
    p.tast("&");
    assert_eq!(p.app.spørsmål().unwrap().spørsmål, "lukke fanen?");
    assert_eq!(stoppes(&p), Some(vec!["t2".to_string()]));
    p.tast("y");
    p.fjern("t2");
    assert_eq!(p.app.agent_terminaler.len(), 1);
    assert_eq!(p.app.vist.as_deref(), Some("t1"), "Claude-fanen tar over");
}

#[test]
fn kryss_på_kortet_stopper_alle_terminalene_og_sier_hva_som_kjører() {
    let mut p = med_claude();
    p.start_terminal(fane("t2", "a", "nvim"));
    p.start_terminal(fane("t3", "a", "zsh"));
    p.start_terminal(fane("t4", "b", "nvim"));
    let t = p.app.agent_terminaler[0].clone();
    p.app.lukk_sesjon(&t);
    assert_eq!(stoppes(&p), Some(vec!["t1".into(), "t2".into(), "t3".into()]));
    assert!(p.app.spørsmål().unwrap().hva.ends_with("Kjører også: nvim."));
}

#[test]
fn spørsmålet_om_å_lukke_sesjonen_nevner_oppgaven() {
    let mut p = med_claude();
    p.varsel("events.title", json!({ "id": "t1", "title": "✳ Lukk meg" }));
    let t = p.app.agent_terminaler[0].clone();
    p.app.lukk_sesjon(&t);
    assert_eq!(p.app.spørsmål().unwrap().hva, "«Lukk meg».");
}

#[test]
fn et_program_som_står_igjen_uten_claude_blir_et_kort() {
    let mut p = med_claude();
    p.start_terminal(fane("t2", "a", "nvim"));
    p.varsel("events.exited", json!({ "id": "t1", "exit": { "code": 0 } }));
    p.fjern("t1");
    assert!(matches!(p.app.agenter.get("t2"), Some(Agent::Rest { program, .. }) if program == "nvim"));
    assert!(p.skjerm().iter().any(|l| l.contains("nvim kjører")));
}

#[test]
fn bare_skall_i_ti_sekunder_stopper_sesjonen_når_tiden_går() {
    let mut p = med_claude();
    p.start_terminal(fane("t2", "a", "zsh"));
    p.varsel("events.exited", json!({ "id": "t1", "exit": { "code": 0 } }));
    p.fjern("t1");
    p.kalt();
    assert!(!p.app.tikk() || p.kalt().is_empty(), "for tidlig");
    p.app.bare_skall_siden.insert(sesjon_id("a"), tester::for_lenge_siden(Duration::from_secs(11)));
    p.app.tikk();
    assert_eq!(p.kalt(), [("terminal.stop", json!({ "id": "t2" }))]);
}
