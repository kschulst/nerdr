use nerdr_core_protocol::terminal::State;
use ratatui::crossterm::cursor::SetCursorStyle;
use serde_json::json;

use super::{Prøve, rader};
use crate::Fokus;

fn med_claude() -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.skjerm();
    p.kalt();
    p
}

fn skjerm(rows: u16, cursor: serde_json::Value) -> serde_json::Value {
    json!({ "id": "t1", "full": true, "cols": 84, "rows": rows, "cursor": cursor })
}

#[test]
fn boksen_gir_terminalen_størrelsen_sin_én_gang() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.skjerm();
    let resize: Vec<_> = p.kalt().into_iter().filter(|(m, _)| *m == "terminal.resize").collect();
    assert_eq!(resize, [("terminal.resize", json!({ "id": "t1", "cols": 84, "rows": 38 }))]);
    p.skjerm();
    assert!(p.kalt_metoder().is_empty(), "samme boks, ingen nytt kall");
}

#[test]
fn en_annen_størrelse_på_boksen_gir_et_nytt_kall() {
    let mut p = med_claude();
    p.app.liste_bredde += 10;
    p.skjerm();
    assert_eq!(p.kalt(), [("terminal.resize", json!({ "id": "t1", "cols": 74, "rows": 38 }))]);
}

#[test]
fn byttet_terminal_får_størrelsen_etter_koblingen() {
    let mut p = med_claude();
    p.claude("t2", State::Working);
    p.skjerm();
    p.kalt();
    p.app.bla(-1);
    p.skjerm();
    let metoder = p.kalt_metoder();
    let pos = |m| metoder.iter().position(|x| *x == m).unwrap();
    assert!(pos("terminal.detach") < pos("terminal.attach") && pos("terminal.attach") < pos("terminal.resize"), "{metoder:?}");
}

#[test]
fn en_terminal_som_har_avsluttet_kobles_ikke_til() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.varsel("events.exited", json!({ "id": "t1", "exit": { "code": 127 } }));
    p.kalt();
    p.app.vis("t1".into());
    p.skjerm();
    assert!(p.kalt_metoder().is_empty());
}

#[test]
fn en_fjernet_terminal_kobles_ikke_fra() {
    let mut p = med_claude();
    p.fjern("t1");
    assert!(p.kalt_metoder().iter().all(|m| *m != "terminal.detach"));
    assert!(p.app.festet.is_none());
}

#[test]
fn markøren_står_der_skjermen_sier_og_er_borte_når_programmet_skjuler_den() {
    let mut p = med_claude();
    p.varsel("terminal.screen", skjerm(5, json!({ "x": 4, "y": 2 })));
    assert_eq!(p.app.markør(), Some((4, 2)));
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 84, "rows": 5, "cursor": { "x": 4, "y": 2, "visible": false } }));
    assert_eq!(p.app.markør(), None);
}

#[test]
fn en_skjerm_høyere_enn_boksen_viser_radene_som_ender_ved_markøren() {
    let mut p = med_claude();
    p.varsel("terminal.screen", skjerm(60, json!({ "x": 0, "y": 45 })));
    assert_eq!(p.app.første_rad(), 8);
    assert_eq!(p.app.markør(), Some((0, 37)));
    assert_eq!(p.app.synlige().len(), 52);
}

#[test]
fn markøren_har_programmets_form_bare_når_tastene_går_dit() {
    let mut p = med_claude();
    p.varsel("terminal.screen", skjerm(5, json!({ "x": 0, "y": 0, "shape": "bar", "blinking": true })));
    assert_eq!(p.app.ønsket_markørform(), SetCursorStyle::DefaultUserShape, "tastene går til lista");
    p.app.fokus = Fokus::Pane;
    assert_eq!(p.app.ønsket_markørform(), SetCursorStyle::BlinkingBar);
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 84, "rows": 5, "cursor": { "x": 0, "y": 0, "shape": "block_hollow" } }));
    assert_eq!(p.app.ønsket_markørform(), SetCursorStyle::SteadyBlock);
}

#[test]
fn brede_tegn_og_cluster_står_på_riktig_kolonne_i_tegningen() {
    let mut p = med_claude();
    p.varsel(
        "terminal.screen",
        json!({ "id": "t1", "full": true, "cols": 84, "rows": 2, "lines": [
            { "y": 0, "runs": [{ "text": "漢字", "width": 2 }, { "text": "x" }] },
            { "y": 1, "runs": [{ "text": "👨‍👩‍👧", "width": 2, "cluster": true }, { "text": "y" }] },
        ] }),
    );
    let skjerm = p.skjerm();
    let x = p.app.visning.x as usize;
    let rad = |y: usize| skjerm[p.app.visning.y as usize + y].chars().skip(x).collect::<Vec<_>>();
    assert_eq!(&rad(0)[..5], ['漢', ' ', '字', ' ', 'x'].as_slice(), "bredde 2 hver, så `x` står i kolonne 4");
    assert_eq!(rad(1)[0], '👨');
}

#[test]
fn rader_hjelperen_gir_to_kolonner_til_brede_tegn() {
    let r = rader(&["中a"]);
    assert_eq!((r[0].runs[0].width, r[0].runs[1].width), (2, 1));
}
