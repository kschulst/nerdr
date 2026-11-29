use std::collections::HashSet;

use nerdr_core_protocol::terminal::{Process, State};
use ratatui::crossterm::event::{MouseButton, MouseEventKind};

use super::{Prøve, kjerne_terminal, status, stoppes};
use crate::popup::Popup;
use crate::utseende::Akse;
use crate::Fokus;
use crate::tegn::{self, Mål};

/// `t1` er klar og `t2` jobber.
fn to_claude() -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.claude("t2", State::Working);
    p
}

fn valgt(p: &Prøve) -> Option<&str> {
    p.app.valgt.as_ref().map(|v| v.id.as_str())
}

#[test]
fn et_klikk_på_et_kort_går_inn_i_claude_en() {
    let mut p = to_claude();
    // Navnet på sesjonen står også over fanene.
    let (x, y) = p.finn("│ t1");
    p.klikk(x, y);
    assert_eq!(valgt(&p), Some("t1"));
    assert!(p.app.fokus == Fokus::Pane);

    let (x, y) = p.finn("│ t2");
    p.klikk(x, y);
    assert_eq!(valgt(&p), Some("t2"));
}

#[test]
fn et_klikk_på_kryssen_som_tegnes_under_musen_spør_om_å_lukke_den() {
    let mut p = to_claude();
    let (x, y) = p.finn("t2");
    p.mus(MouseEventKind::Moved, x, y);
    // Kortet starter raden over navnet, og fanen har sin egen ×.
    let kryss_y = y - 1;
    let kryss_x = p.skjerm()[kryss_y as usize].chars().position(|c| c == '×').expect("kryssen er tegnet") as u16;
    p.klikk(kryss_x, kryss_y);
    assert_eq!(stoppes(&p), Some(vec!["t2".to_string()]));
}

#[test]
fn ny_sesjon_åpner_velgeren() {
    let mut p = to_claude();
    let (x, y) = p.finn("ny sesjon");
    p.klikk(x, y);
    assert!(matches!(p.app.popup, Some(Popup::Velger(_))));
}

#[test]
fn sorteringen_bytter_orden() {
    let mut p = to_claude();
    let før = p.app.utseende.indeks(Akse::Orden);
    let (x, y) = p.finn("prioritert");
    p.klikk(x, y);
    assert_ne!(p.app.utseende.indeks(Akse::Orden), før);
}

#[test]
fn fanen_viser_programmet_og_midtknappen_spør_om_å_lukke() {
    let mut p = to_claude();
    p.tast("Enter");
    p.endre("t1", |t| t.foreground = Some(Process { pid: 5, name: "claude".into() }));
    p.varsel("events.foreground", serde_json::json!({ "id": "t1", "foreground": Process { pid: 5, name: "claude".into() } }));
    let (x, y) = p.finn("claude");
    p.mus(MouseEventKind::Down(MouseButton::Middle), x, y);
    assert_eq!(stoppes(&p), Some(vec![p.app.vist.clone().unwrap()]));
}

#[test]
fn et_klikk_inni_en_popup_lar_den_stå_og_utenfor_lukker_den() {
    let mut p = to_claude();
    p.app.popup = Some(Popup::Utseende(Akse::Kortdesign));
    let (x, y) = p.finn("innstillinger");
    p.klikk(x, y);
    assert!(p.app.popup.is_some());
    p.klikk(0, 39);
    assert!(p.app.popup.is_none());
}

#[test]
fn en_fane_som_ikke_får_plass_kan_ikke_treffes() {
    let mut p = Prøve::ny();
    for i in 1..=8 {
        let mut t = kjerne_terminal(&format!("t{i}"));
        t.session = "s-samme".into();
        t.labels.insert("nerdr.startet".into(), "1".into());
        t.labels.insert("nerdr.claude".into(), "1".into());
        t.status = Some(status(State::Idle, 1));
        t.foreground = Some(Process { pid: 50 + i, name: format!("vindu-{i}-xxxxxxxxxxxxx") });
        p.start_terminal(t);
    }
    let skjerm = p.skjerm();
    assert!(!skjerm[0].contains("vindu-8"), "den siste fanen får ikke plass");
    let truffet: HashSet<String> = (0..120)
        .filter_map(|x| match tegn::treff::mål(&p.app, x, 0) {
            Some(Mål::Fane(v) | Mål::LukkFane(v)) => Some(v),
            _ => None,
        })
        .collect();
    assert!(!truffet.is_empty() && !truffet.contains("t8"), "{truffet:?}");
}

#[test]
fn hjulet_ruller_lista_også_over_ny_sesjon() {
    let mut p = Prøve::ny();
    for i in 1..=30 {
        p.claude(&format!("t{i}"), State::Idle);
    }
    let (x, y) = p.finn("ny sesjon");
    p.skjerm();
    p.mus(MouseEventKind::ScrollDown, x, y);
    assert!(p.app.liste_rull > 0);
}

#[test]
fn et_klikk_på_pluss_starter_et_skall_i_sesjonen() {
    let mut p = to_claude();
    p.tast("Enter");
    p.kalt();
    let (x, y) = p.finn(" + ");
    p.klikk(x, y);
    assert!(p.kalt().iter().any(|(m, k)| *m == "terminal.start" && k["session"].is_string()));
}
