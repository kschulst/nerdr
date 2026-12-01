use nerdr_core_protocol::terminal::State;
use ratatui::crossterm::event::{MouseButton, MouseEventKind};
use serde_json::{Value, json};

use super::Prøve;
use crate::Fokus;

/// En Claude i panen. Skjermen er 38 rader og begynner på linje 100, så
/// linjene 0–99 er historikk, og første rad på skjermen heter «skjerm».
fn med_historikk() -> Prøve {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.skjerm();
    p.app.fokus = Fokus::Pane;
    p.varsel(
        "terminal.screen",
        json!({ "id": "t1", "full": true, "cols": 84, "rows": 38, "top": 100,
                "lines": [{ "y": 0, "runs": [{ "text": "skjerm" }] }] }),
    );
    p.kalt();
    p
}

fn rader(fra: u64, til: u64) -> Vec<Value> {
    (fra..til).map(|n| json!({ "runs": [{ "text": format!("h{n}") }] })).collect()
}

fn svar(p: &mut Prøve, fra: u64, til: u64, start: u64) {
    p.svar_på("terminal.scrollback", json!({ "from": fra, "rows": rader(fra, til), "start": start, "end": 100 }));
}

fn hjul(p: &mut Prøve, opp: bool) {
    let v = p.app.visning;
    p.mus(if opp { MouseEventKind::ScrollUp } else { MouseEventKind::ScrollDown }, v.x + 5, v.y + 3);
}

fn scrollback(p: &mut Prøve) -> Vec<Value> {
    p.kalt().into_iter().filter(|(m, _)| *m == "terminal.scrollback").map(|(_, v)| v).collect()
}

#[test]
fn hjulet_uten_musesporing_ruller_tre_rader_og_ber_om_radene_over() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    assert_eq!(p.app.aktiv_pane.rull, 3);
    assert_eq!(p.app.topplinje(), 97);
    // Skjermen er 38 rader, så en side til på hver side av 97..135, og skjermen starter på 100.
    // Ingen andre kall: hjulet går ikke til programmet.
    assert_eq!(p.kalt(), [("terminal.scrollback", json!({ "id": "t1", "from": 59, "count": 41 }))]);
}

#[test]
fn radene_vises_når_svaret_kommer_og_hjulet_ned_går_tilbake() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    svar(&mut p, 59, 100, 0);
    let skjerm = p.skjerm();
    let y = p.app.visning.y as usize;
    assert!(skjerm[y].contains("h97"), "{:?}", &skjerm[y..y + 4]);
    assert!(skjerm[y + 3].contains("skjerm"));
    hjul(&mut p, false);
    assert_eq!(p.app.aktiv_pane.rull, 0);
    assert!(p.skjerm()[y].contains("skjerm"));
}

#[test]
fn rullingen_stopper_ved_den_eldste_raden_kjernen_har() {
    let mut p = med_historikk();
    for _ in 0..40 {
        hjul(&mut p, true);
    }
    svar(&mut p, 0, 100, 60);
    assert_eq!(p.app.aktiv_pane.rull, 40, "100 - 60");
    hjul(&mut p, true);
    assert_eq!(p.app.aktiv_pane.rull, 40);
    assert_eq!(p.app.topplinje(), 60);
}

#[test]
fn ny_tekst_skyver_ikke_visningen_når_den_er_rullet_opp() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    svar(&mut p, 59, 100, 0);
    p.kalt();
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 84, "rows": 38, "top": 105 }));
    assert_eq!(p.app.aktiv_pane.rull, 8);
    assert_eq!(p.app.topplinje(), 97, "samme linje øverst");
    assert_eq!(scrollback(&mut p).len(), 1, "linjene 100–104 er historikk nå");
}

#[test]
fn ny_tekst_i_bunnen_holder_visningen_i_bunnen() {
    let mut p = med_historikk();
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 84, "rows": 38, "top": 105 }));
    assert_eq!(p.app.aktiv_pane.rull, 0);
    assert!(scrollback(&mut p).is_empty());
}

#[test]
fn å_skrive_ruller_til_bunnen_og_fjerner_markeringen() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    p.app.aktiv_pane.markering = Some(crate::markering::Markering::ny("t1".into(), (0, 0)));
    p.tast("a");
    assert_eq!(p.app.aktiv_pane.rull, 0);
    assert!(p.app.aktiv_pane.markering.is_none());
}

#[test]
fn ny_bredde_gir_nye_radnumre_så_historikken_og_rullingen_nullstilles() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    svar(&mut p, 59, 100, 0);
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 70, "rows": 38, "top": 120 }));
    assert_eq!(p.app.aktiv_pane.rull, 0);
    assert!(p.app.rad(97).is_none());
}

#[test]
fn en_markering_over_grensen_mellom_historikk_og_skjerm_kopierer_begge() {
    let mut p = med_historikk();
    hjul(&mut p, true);
    svar(&mut p, 59, 100, 0);
    p.skjerm();
    let v = p.app.visning;
    // Linje 98 er rad 1 i boksen, og linje 100 er rad 3.
    p.mus(MouseEventKind::Down(MouseButton::Left), v.x, v.y + 1);
    p.mus(MouseEventKind::Drag(MouseButton::Left), v.x + 2, v.y + 3);
    p.mus(MouseEventKind::Up(MouseButton::Left), v.x + 2, v.y + 3);
    let m = p.app.aktiv_pane.markering.as_ref().expect("markeringen står");
    assert_eq!(m.tekst(|l| p.app.rad(l), 84), "h98\nh99\nskj");
    assert!(p.sendt_input().is_empty());
}

#[test]
fn en_markering_står_på_samme_tekst_når_ny_tekst_kommer_og_hentes_når_den_har_rullet_ut() {
    let mut p = med_historikk();
    let v = p.app.visning;
    p.mus(MouseEventKind::Down(MouseButton::Left), v.x, v.y);
    p.mus(MouseEventKind::Drag(MouseButton::Left), v.x + 2, v.y);
    p.mus(MouseEventKind::Up(MouseButton::Left), v.x + 2, v.y);
    p.kalt();
    p.varsel("terminal.screen", json!({ "id": "t1", "cols": 84, "rows": 38, "top": 103 }));
    assert_eq!(scrollback(&mut p), [json!({ "id": "t1", "from": 100, "count": 1 })]);
}

#[test]
fn kopimodus_ruller_opp_med_k_og_gg_går_til_den_eldste_raden() {
    let mut p = med_historikk();
    p.tast("C-b");
    p.tast("[");
    assert!(p.app.aktiv_pane.kopimodus.is_some());
    p.tast("g");
    p.tast("g");
    assert_eq!(p.app.aktiv_pane.rull, 100, "start er ikke kjent før første svar");
    assert!(!scrollback(&mut p).is_empty());
    svar(&mut p, 0, 60, 50);
    assert_eq!(p.app.aktiv_pane.rull, 50);
    assert_eq!(p.app.aktiv_pane.kopimodus.as_ref().map(|k| k.markør.0), Some(50));
}
