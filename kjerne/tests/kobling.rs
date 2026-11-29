mod felles;

use felles::{IsolertKjerne, kall, start_sleep, vent_på};
use nerdr_core_protocol::ErrorKind;
use nerdr_kjerne::kobling::Melding;
use serde_json::json;

#[test]
fn hello_og_et_kall_med_id_gir_svar_til_riktig_id() {
    let kjerne = IsolertKjerne::start();
    let (mut kobling, mottaker) = kjerne.koble();

    let første = kobling.kall("terminal.list", json!({})).unwrap();
    let andre = kobling.kall("terminal.list", json!({})).unwrap();
    assert_ne!(første, andre);
    for id in [første, andre] {
        let svar = felles::vent_på_svar(&mottaker, id).unwrap();
        assert_eq!(svar["terminals"], json!([]));
    }
}

#[test]
fn et_kall_som_feiler_gir_feiltypen() {
    let kjerne = IsolertKjerne::start();
    let (mut kobling, mottaker) = kjerne.koble();

    let id = kobling.kall("terminal.get", json!({"id": "t99"})).unwrap();
    let feil = felles::vent_på_svar(&mottaker, id).unwrap_err();
    assert_eq!(feil.data.kind, ErrorKind::NotFound);
}

#[test]
fn abonnementet_gir_started_nar_en_terminal_starter() {
    let kjerne = IsolertKjerne::start();
    let (mut kobling, mottaker) = kjerne.koble();

    kall(&mut kobling, &mottaker, "events.subscribe", json!({}));
    // Varselet kan komme før svaret, så begge leses i samme løkke.
    let start_id = start_sleep(&mut kobling);
    let (mut startet, mut svar) = (None, None);
    vent_på(&mottaker, |m| {
        match m {
            Melding::Varsel(v) if v.method == "events.started" => {
                startet = Some(v.params["id"].clone());
            }
            Melding::Svar { id, svar: Ok(v) } if *id == start_id => svar = Some(v["id"].clone()),
            _ => {}
        }
        (startet.is_some() && svar.is_some()).then_some(())
    });
    assert_eq!(startet, svar);
    let id = svar.unwrap().as_str().unwrap().to_string();

    kall(&mut kobling, &mottaker, "terminal.stop", json!({"id": id}));
}

#[test]
fn når_kjernen_stoppes_kommer_lukket() {
    let kjerne = IsolertKjerne::start();
    let (_kobling, mottaker) = kjerne.koble();
    drop(kjerne);

    vent_på(&mottaker, |m| matches!(m, Melding::Lukket(_)).then_some(()));
}
