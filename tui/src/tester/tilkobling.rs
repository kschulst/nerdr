use nerdr_core_protocol::terminal::State;
use crate::omverden::Melding;

use super::Prøve;

#[test]
fn oppstarten_ber_om_lista_og_hendelsene_med_en_gang() {
    let mut p = Prøve::uten_svar();
    assert_eq!(p.kalt_metoder(), ["events.subscribe"]);
    assert!(p.app.venter.len() == 1);
    p.lista();
    assert!(p.app.venter.is_empty());
}

#[test]
fn kjernen_som_lukker_gir_en_ferdig_nerdr_med_grunnen() {
    let mut p = Prøve::ny();
    p.claude("t1", State::Idle);
    p.melding(Melding::Lukket("Kjernen lukket tilkoblingen".into()));
    assert_eq!(p.app.ferdig.as_deref(), Some("Kjernen lukket tilkoblingen"));
}

#[test]
fn en_linje_som_ikke_kan_tolkes_gjør_ingenting() {
    let mut p = Prøve::ny();
    assert!(!p.melding(Melding::Ugyldig));
    assert!(p.app.ferdig.is_none());
}

#[test]
fn feil_på_abonnementet_stopper_nerdr() {
    let mut p = Prøve::uten_svar();
    p.feil_med("events.subscribe", nerdr_core_protocol::ErrorKind::NotFound, "ingen kjerne");
    assert!(p.app.ferdig.as_deref().is_some_and(|f| f.contains("ingen kjerne")));
}

#[test]
fn svar_på_ukjente_kall_og_ukjente_hendelser_hoppes_over() {
    let mut p = Prøve::ny();
    assert!(!p.melding(Melding::Svar { id: 999, svar: Ok(serde_json::json!({})) }));
    assert!(!p.varsel("events.noe-nytt", serde_json::json!({})));
}

#[test]
fn tilkoblingen_som_lukkes_gir_norsk_tekst() {
    use crate::omverden::melding;
    use nerdr_client::link::{CloseReason, Message};

    let tekst = |grunn| match melding(Message::Closed(grunn)) {
        Melding::Lukket(tekst) => tekst,
        _ => unreachable!(),
    };
    assert_eq!(tekst(CloseReason::CoreClosed), "Kjernen lukket tilkoblingen");
    assert_eq!(tekst(CloseReason::ReadFailed(std::io::Error::other("brutt"))), "Leste ikke fra kjernen: brutt");
}
