use std::collections::HashSet;

use ratatui::crossterm::event::Event;

use super::Prøve;
use crate::handlinger::Handlinger;
use crate::popup::Popup;
use crate::utseende::Akse;
use crate::{Hendelse, Ja, Spørsmål};
use crate::velger::Velger;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::search::Roots;

fn handlinger(p: &Prøve) -> Popup {
    Popup::Handlinger(Handlinger::ny(&p.app.prefiks.navn(), &p.app.utseende))
}

fn velger() -> Popup {
    Popup::Velger(Velger::ny(false, ClaudeCode::at("/finnes/ikke"), HashSet::new(), Roots::from_env()))
}

fn lukke() -> Popup {
    Popup::Spør(Spørsmål { spørsmål: "lukke sesjonen?", hva: "x".into(), ja: "lukk", svar: Ja::Stopp(vec!["t1".into()]) })
}

fn alle(p: &Prøve) -> Vec<Popup> {
    vec![Popup::Hjelp(0), Popup::Utseende(Akse::Kortdesign), lukke(), handlinger(p), velger()]
}

fn lim_inn(p: &mut Prøve, tekst: &str) {
    p.app.håndter(Hendelse::Term(Event::Paste(tekst.into())));
}

#[test]
fn esc_lukker_hver_popup() {
    let mut p = Prøve::ny();
    p.kalt();
    for popup in alle(&p) {
        p.app.popup = Some(popup);
        p.tast("Esc");
        assert!(p.app.popup.is_none());
    }
    assert!(p.kalt().is_empty());
}

#[test]
fn en_tast_som_ikke_lukker_lar_popupen_stå() {
    let mut p = Prøve::ny();
    p.app.popup = Some(Popup::Utseende(Akse::Kortdesign));
    p.tast("j");
    assert!(matches!(p.app.popup, Some(Popup::Utseende(akse)) if akse != Akse::Kortdesign));

    p.app.popup = Some(handlinger(&p));
    p.tast("z");
    assert!(matches!(&p.app.popup, Some(Popup::Handlinger(h)) if h.felt.søk == "z"));

    p.app.popup = Some(velger());
    p.tast("z");
    assert!(matches!(&p.app.popup, Some(Popup::Velger(v)) if v.søk() == "z"));
}

#[test]
fn hjelpen_som_får_plass_lukkes_av_hver_tast() {
    let mut p = Prøve::ny();
    p.app.popup = Some(Popup::Hjelp(0));
    p.tast("j");
    assert!(p.app.popup.is_none());
}

#[test]
fn lukke_sender_bare_ved_y() {
    let mut p = Prøve::ny();
    p.kalt();
    p.app.popup = Some(lukke());
    p.tast("n");
    assert!(p.app.popup.is_none() && p.kalt().is_empty());
    p.app.popup = Some(lukke());
    p.tast("y");
    assert_eq!(p.kalt(), [("terminal.stop", serde_json::json!({ "id": "t1" }))]);
}

#[test]
fn enter_i_handlingene_kjører_valget_og_lukker() {
    let mut p = Prøve::ny();
    p.app.popup = Some(handlinger(&p));
    for tegn in "hjelp".chars() {
        p.tast(&tegn.to_string());
    }
    p.tast("Enter");
    assert!(matches!(p.app.popup, Some(Popup::Hjelp(0))));
}

#[test]
fn enter_i_velgeren_uten_treff_lar_den_stå() {
    let mut p = Prøve::ny();
    p.app.popup = Some(velger());
    p.tast("Enter");
    assert!(matches!(p.app.popup, Some(Popup::Velger(_))));
}

#[test]
fn ctrl_r_bytter_i_velgeren_og_gjør_ingenting_i_handlingene() {
    let mut p = Prøve::ny();
    p.app.popup = Some(velger());
    p.tast("C-r");
    assert!(matches!(&p.app.popup, Some(Popup::Velger(v)) if v.fortsett()));

    p.app.popup = Some(handlinger(&p));
    p.tast("C-r");
    assert!(matches!(&p.app.popup, Some(Popup::Handlinger(h)) if h.felt.søk.is_empty()));
}

#[test]
fn innliming_går_til_søkefeltet_og_ellers_ikke_til_panen() {
    let mut p = Prøve::ny();
    p.kalt();
    p.app.popup = Some(handlinger(&p));
    lim_inn(&mut p, "kopimodus");
    assert!(matches!(&p.app.popup, Some(Popup::Handlinger(h)) if h.felt.søk == "kopimodus"));

    for popup in [Popup::Hjelp(0), Popup::Utseende(Akse::Kortdesign), lukke()] {
        p.app.popup = Some(popup);
        lim_inn(&mut p, "ikke til panen");
    }
    assert!(p.kalt().is_empty());
}
