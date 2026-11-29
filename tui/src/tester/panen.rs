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

mod input {
    use nerdr_core_protocol::ErrorKind;
    use nerdr_core_protocol::terminal::State;
    use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
    use serde_json::{Value, json};

    use crate::Fokus;
    use crate::popup::Popup;
    use crate::tester::Prøve;

    /// En Claude, og tastene går dit.
    fn i_panen() -> Prøve {
        let mut p = Prøve::ny();
        p.claude("t1", State::Idle);
        p.skjerm();
        p.app.fokus = Fokus::Pane;
        p.kalt();
        p
    }

    fn text(t: &str) -> Value {
        json!({ "type": "text", "text": t })
    }

    fn tast(key: &str, mods: &[&str]) -> Value {
        json!({ "type": "key", "key": key, "mods": mods, "action": "press", "text": null, "unshifted": null })
    }

    fn skjerm_med(p: &mut Prøve, cols: u16, rows: u16, modes: Value) {
        p.varsel("terminal.screen", json!({ "id": "t1", "full": true, "cols": cols, "rows": rows, "modes": modes }));
    }

    #[test]
    fn tastene_i_panen_går_til_terminalen_som_vises() {
        let mut p = i_panen();
        p.tast("a");
        assert_eq!(p.kalt(), [("terminal.input", json!({ "id": "t1", "events": [text("a")] }))]);
    }

    #[test]
    fn tastene_i_lista_går_ikke_til_terminalen() {
        let mut p = i_panen();
        p.app.fokus = Fokus::Liste;
        p.tast("a");
        p.tast("Enter");
        assert!(p.sendt_input().is_empty());
    }

    #[test]
    fn esc_i_panen_går_til_programmet_og_blir_i_panen() {
        let mut p = i_panen();
        p.tast("Esc");
        assert_eq!(p.sendt_input(), [tast("Escape", &[])]);
        assert!(p.app.fokus == Fokus::Pane);
    }

    #[test]
    fn ctrl_c_går_til_programmet_og_ikke_ut_av_nerdr() {
        let mut p = i_panen();
        p.tast("C-c");
        assert_eq!(p.sendt_input(), [tast("KeyC", &["ctrl"])]);
        assert!(p.app.ferdig.is_none());
    }

    #[test]
    fn prefikset_to_ganger_sender_prefikset_og_en_prefikstast_sender_ingenting() {
        let mut p = i_panen();
        p.tast("C-b");
        p.tast("C-b");
        assert_eq!(p.sendt_input(), [tast("KeyB", &["ctrl"])]);
        p.tast("C-b");
        p.tast("w");
        assert!(p.sendt_input().is_empty());
        assert!(p.app.fokus == Fokus::Liste, "C-b w går ut av panen");
    }

    #[test]
    fn å_skrive_fjerner_markeringen_og_ruller_til_bunnen() {
        let mut p = i_panen();
        p.app.aktiv_pane.markering = Some(crate::markering::Markering::ny("t1".into(), (0, 0)));
        p.tast("a");
        assert!(p.app.aktiv_pane.markering.is_none());
    }

    #[test]
    fn innliming_går_som_paste_med_lf() {
        let mut p = i_panen();
        p.lim_inn("en\r\nto");
        assert_eq!(p.sendt_input(), [json!({ "type": "paste", "text": "en\nto", "allow_unsafe": false })]);
    }

    #[test]
    fn innliming_i_lista_gjør_ingenting() {
        let mut p = i_panen();
        p.app.fokus = Fokus::Liste;
        p.lim_inn("hei");
        assert!(p.sendt_input().is_empty());
    }

    #[test]
    fn avvist_innliming_spør_og_y_sender_den_samme_teksten_en_gang_til() {
        let mut p = i_panen();
        p.lim_inn("rm -rf x\nneste");
        p.kalt();
        p.feil_med("terminal.input", ErrorKind::UnsafePaste, "kan kjøre kommandoer");
        assert!(matches!(p.app.popup, Some(Popup::Spør(_))));
        assert!(p.skjerm().iter().any(|l| l.contains("lim inn")));
        p.tast("y");
        assert!(p.app.popup.is_none());
        assert_eq!(p.sendt_input(), [json!({ "type": "paste", "text": "rm -rf x\nneste", "allow_unsafe": true })]);
    }

    #[test]
    fn n_på_den_avviste_innlimingen_sender_ingenting() {
        let mut p = i_panen();
        p.lim_inn("a\nb");
        p.kalt();
        p.feil_med("terminal.input", ErrorKind::UnsafePaste, "x");
        p.tast("n");
        assert!(p.app.popup.is_none() && p.kalt().is_empty());
    }

    #[test]
    fn en_annen_feil_fra_input_blir_en_beskjed() {
        let mut p = i_panen();
        p.tast("a");
        p.feil_med("terminal.input", ErrorKind::Exited, "t1 has exited");
        assert!(p.app.popup.is_none());
        assert_eq!(p.app.beskjed.as_ref().map(|(t, _)| t.as_str()), Some("t1 has exited"));
    }

    #[test]
    fn musen_går_til_programmet_når_det_sporer_musen_med_kolonne_og_rad_fra_boksen() {
        let mut p = i_panen();
        skjerm_med(&mut p, 84, 38, json!({ "mouse": true }));
        let v = p.app.visning;
        p.mus(MouseEventKind::Down(MouseButton::Left), v.x + 5, v.y + 3);
        p.mus(MouseEventKind::Up(MouseButton::Left), v.x + 5, v.y + 3);
        let mus = |action: &str| json!({ "type": "mouse", "action": action, "button": "left", "col": 5, "row": 3, "mods": [] });
        assert_eq!(p.sendt_input(), [mus("press"), mus("release")]);
        assert!(p.app.aktiv_pane.markering.is_none());
    }

    #[test]
    fn hjulet_går_som_wheel_og_bevegelsen_uten_knapp_som_motion() {
        let mut p = i_panen();
        skjerm_med(&mut p, 84, 38, json!({ "mouse": true }));
        let v = p.app.visning;
        p.mus(MouseEventKind::ScrollUp, v.x + 1, v.y + 1);
        p.mus(MouseEventKind::Moved, v.x + 2, v.y + 1);
        assert_eq!(
            p.sendt_input(),
            [
                json!({ "type": "mouse", "action": "press", "button": "wheel_up", "col": 1, "row": 1, "mods": [] }),
                json!({ "type": "mouse", "action": "motion", "button": null, "col": 2, "row": 1, "mods": [] }),
            ]
        );
    }

    #[test]
    fn en_posisjon_utenfor_terminalen_sendes_ikke() {
        let mut p = i_panen();
        skjerm_med(&mut p, 10, 5, json!({ "mouse": true }));
        let v = p.app.visning;
        p.mus(MouseEventKind::Down(MouseButton::Left), v.x + 20, v.y + 2);
        p.mus(MouseEventKind::Down(MouseButton::Left), v.x + 2, v.y + 10);
        assert!(p.sendt_input().is_empty());
    }

    #[test]
    fn uten_musesporing_starter_et_klikk_en_markering_og_ingenting_sendes() {
        let mut p = i_panen();
        skjerm_med(&mut p, 84, 38, json!({}));
        let v = p.app.visning;
        p.mus(MouseEventKind::Down(MouseButton::Left), v.x + 5, v.y + 3);
        assert!(p.app.aktiv_pane.markering.is_some());
        assert!(p.sendt_input().is_empty());
    }

    #[test]
    fn hjulet_på_alternativ_skjerm_uten_musesporing_gir_tre_piler() {
        let mut p = i_panen();
        skjerm_med(&mut p, 84, 38, json!({ "alternate_screen": true }));
        let v = p.app.visning;
        p.mus(MouseEventKind::ScrollUp, v.x + 5, v.y + 3);
        assert_eq!(p.kalt(), [("terminal.input", json!({ "id": "t1", "events": [tast("ArrowUp", &[]), tast("ArrowUp", &[]), tast("ArrowUp", &[])] }))]);
        p.mus(MouseEventKind::ScrollDown, v.x + 5, v.y + 3);
        assert_eq!(p.sendt_input().len(), 3);
    }

    #[test]
    fn hjulet_uten_alternativ_skjerm_og_uten_musesporing_gjør_ingenting() {
        let mut p = i_panen();
        skjerm_med(&mut p, 84, 38, json!({}));
        let v = p.app.visning;
        p.mus(MouseEventKind::ScrollUp, v.x + 5, v.y + 3);
        assert!(p.sendt_input().is_empty());
    }

    #[test]
    fn fokus_går_til_terminalen_også_når_tastene_går_til_lista() {
        let mut p = i_panen();
        p.app.fokus = Fokus::Liste;
        p.fokus(false);
        p.fokus(true);
        assert_eq!(
            p.sendt_input(),
            [json!({ "type": "focus", "focused": false }), json!({ "type": "focus", "focused": true })]
        );
    }

    #[test]
    fn en_ny_terminal_får_fokus_etter_koblingen_og_størrelsen_etter_fokus() {
        let mut p = i_panen();
        p.claude("t2", State::Working);
        p.skjerm();
        p.kalt();
        p.app.bla(-1);
        p.skjerm();
        let kall: Vec<_> = p.kalt().into_iter().map(|(m, _)| m).filter(|m| *m != "terminal.label").collect();
        let pos = |m: &str| kall.iter().position(|x| *x == m).unwrap();
        // Den forrige mister fokus før den kobles fra, og den nye får det før størrelsen.
        assert_eq!(&kall[..4], ["terminal.input", "terminal.detach", "terminal.attach", "terminal.input"], "{kall:?}");
        assert!(pos("terminal.resize") > 3);
    }

    #[test]
    fn mens_vertsterminalen_ikke_har_fokus_får_en_ny_terminal_det_ikke() {
        let mut p = i_panen();
        p.fokus(false);
        p.claude("t2", State::Working);
        p.skjerm();
        p.kalt();
        p.app.bla(-1);
        let kall: Vec<_> = p.kalt().into_iter().map(|(m, _)| m).filter(|m| *m != "terminal.label").collect();
        assert_eq!(kall, ["terminal.detach", "terminal.attach"]);
    }

    #[test]
    fn piltaster_og_funksjonstaster_går_med_navn() {
        let mut p = i_panen();
        p.tast_med(KeyCode::Up, KeyModifiers::NONE);
        p.tast_med(KeyCode::F(5), KeyModifiers::NONE);
        assert_eq!(p.sendt_input(), [tast("ArrowUp", &[]), tast("F5", &[])]);
    }
}
