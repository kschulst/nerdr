//! `liste`, `ny` og `samtaler` mot en isolert kjerne, med `falsk-claude.sh` som Claude.

#[path = "../../client/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use common::{IsolatedCore, wait_for};
use nerdr_client::link::Message;
use serde_json::Value;

/// Testens egen mappe, med skallet og konfigmappa til Claude Code.
struct Miljø {
    rot: PathBuf,
    skall: PathBuf,
    konfig: PathBuf,
}

impl Miljø {
    fn ny(navn: &str) -> Miljø {
        let rot = PathBuf::from(format!("/tmp/nk-{}-{navn}", std::process::id()));
        let _ = fs::remove_dir_all(&rot);
        let konfig = rot.join("konfig");
        fs::create_dir_all(konfig.join("sessions")).unwrap();
        fs::create_dir_all(konfig.join("projects")).unwrap();
        let falsk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/falsk-claude.sh");
        // nerdr starter `$SHELL -l -i -c 'claude "$@"' claude <args>`. Dette skallet
        // hopper over det og kjører den falske Claude med argumentene, så ingen
        // oppstartsfil eller `claude` i PATH kommer med i testen.
        let skall = rot.join("skall");
        fs::write(
            &skall,
            format!(
                "#!/bin/sh\nshift 5\nprintf '\\033]7501;state=blocked:kind=permission:app=claude-code\\007'\nexec /bin/sh {} \"$@\"\n",
                falsk.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&skall, fs::Permissions::from_mode(0o755)).unwrap();
        Miljø { rot, skall, konfig }
    }

    fn mappe(&self, navn: &str) -> PathBuf {
        let mappe = self.rot.join(navn);
        fs::create_dir_all(&mappe).unwrap();
        fs::canonicalize(mappe).unwrap()
    }

    fn nerdr(&self, socket: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nerdr"))
            .args(args)
            .env("NERDR_CORE_SOCKET", socket)
            // Ingen test skal starte en kjerne selv.
            .env("NERDR_CORE", "/finnes/ikke/nerdr-core")
            .env("CLAUDE_CONFIG_DIR", &self.konfig)
            .env("SHELL", &self.skall)
            .output()
            .unwrap()
    }

    fn json(&self, socket: &Path, args: &[&str]) -> Value {
        let ut = self.nerdr(socket, args);
        assert!(ut.status.success(), "{}", String::from_utf8_lossy(&ut.stderr));
        serde_json::from_slice(&ut.stdout).unwrap()
    }
}

impl Drop for Miljø {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.rot);
    }
}

fn tekst(ut: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&ut.stdout), String::from_utf8_lossy(&ut.stderr))
}

/// Kjernen får status og tittel fra terminalen noen millisekunder etter at den er startet.
fn vent_på_liste(m: &Miljø, socket: &Path, ferdig: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let liste = m.json(socket, &["liste", "--json"]);
        if ferdig(&liste) {
            return liste;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "fikk ikke lista i tide: {liste}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn ny_starter_claude_og_liste_viser_at_den_spør() {
    let m = Miljø::ny("ny");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");

    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json", "--navn", "ticket 11", "--", "it's $HOME"]);

    assert_eq!(ny["sesjon"], "ticket 11");
    assert!(ny["sesjon_id"].is_string());
    let id = ny["terminal"].as_str().unwrap();

    let liste = vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["merke"] == "spør" && !l["sesjoner"][0]["oppgave"].is_null());
    let s = &liste["sesjoner"][0];
    assert_eq!(s["terminal"], id);
    assert_eq!(s["sesjon"], "ticket 11");
    assert_eq!(s["sesjon_id"], ny["sesjon_id"]);
    assert_eq!(s["mappe"], mappe.to_str().unwrap());
    assert_eq!(s["oppgave"], "Fiks testene");

    let tekst = tekst(&m.nerdr(&kjerne.socket, &["liste"]));
    assert!(tekst.starts_with("AKTIVE\n●  "), "{tekst}");
    assert!(tekst.contains(id) && tekst.contains("ticket 11  prosjekt") && tekst.contains("Fiks testene"), "{tekst}");
}

#[test]
fn samme_mappe_igjen_gir_neste_sesjonsnavn() {
    let m = Miljø::ny("navn");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("api");

    let første = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json"]);
    let andre = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json"]);

    assert_eq!((første["sesjon"].as_str(), andre["sesjon"].as_str()), (Some("api"), Some("api-2")));
    assert_ne!(første["terminal"], andre["terminal"]);
}

#[test]
fn en_samtale_som_kjører_startes_ikke_en_gang_til() {
    let m = Miljø::ny("kjorer");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");
    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json"]);
    let id = ny["terminal"].as_str().unwrap();

    // Claude Code skriver registerfila på pid-en til forgrunnsprosessen.
    let (mut link, mottaker) = kjerne.connect();
    let kall = link.call_value("terminal.get", serde_json::json!({ "id": id })).unwrap();
    let svar = wait_for(&mottaker, |m| match m {
        Message::Reply { id: i, result } if *i == kall => Some(result.clone().expect("terminal.get feilet")),
        _ => None,
    });
    let pid = svar["foreground"]["pid"].as_u64().or(svar["pid"].as_u64()).unwrap();
    let samtale = "11111111-1111-1111-1111-111111111111";
    fs::write(m.konfig.join(format!("sessions/{pid}.json")), format!(r#"{{"sessionId":"{samtale}","updatedAt":1}}"#)).unwrap();

    let ut = m.nerdr(&kjerne.socket, &["ny", "--fortsett", samtale]);

    assert!(!ut.status.success());
    assert!(tekst(&ut).contains(&format!("samtalen {samtale} kjører alt, i {id}")), "{}", tekst(&ut));
    let liste = vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["samtale"] == samtale);
    assert_eq!(liste["sesjoner"][0]["samtale"], samtale);
}

#[test]
fn ugyldige_argumenter_gir_feil_uten_å_starte_noe() {
    let m = Miljø::ny("feil");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");

    let ukjent = m.nerdr(&kjerne.socket, &["ny", "--fortsett", "finnes-ikke"]);
    let ugyldig = m.nerdr(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--fortsett", "abc; ls"]);
    let uten_mappe = m.nerdr(&kjerne.socket, &["ny", "/finnes/ikke"]);

    assert!(tekst(&ukjent).contains("fant ingen samtale med id finnes-ikke"), "{}", tekst(&ukjent));
    assert!(tekst(&ugyldig).contains("er ikke en id for en samtale"), "{}", tekst(&ugyldig));
    assert!(tekst(&uten_mappe).contains("fant ikke mappa /finnes/ikke"), "{}", tekst(&uten_mappe));
    assert_eq!(m.json(&kjerne.socket, &["liste", "--json"])["sesjoner"], serde_json::json!([]));
}

#[test]
fn uten_kjerne_er_det_ingen_claude_og_ingenting_startes() {
    let m = Miljø::ny("uten");
    let socket = m.rot.join("ingen.sock");

    let ut = m.nerdr(&socket, &["liste"]);
    let json = m.json(&socket, &["liste", "--json"]);
    let samtaler = m.json(&socket, &["samtaler", "--json"]);

    assert!(ut.status.success());
    assert_eq!(tekst(&ut), "Ingen Claude-er.\n");
    assert_eq!(json["sesjoner"], serde_json::json!([]));
    assert_eq!(samtaler["samtaler"], serde_json::json!([]));
    assert!(!socket.exists());
}

#[test]
fn et_ukjent_flagg_gir_bruken() {
    let m = Miljø::ny("socket");
    let socket = m.rot.join("ingen.sock");

    let ut = m.nerdr(&socket, &["-L", "annen", "liste"]);

    assert_eq!(ut.status.code(), Some(2));
    assert!(tekst(&ut).contains("bruk: nerdr"), "{}", tekst(&ut));
}

#[test]
fn en_samtale_som_kjører_i_en_annen_kjerne_startes_ikke_her() {
    let m = Miljø::ny("annen");
    let kjerne = IsolatedCore::start();
    // En prosess som lever og ikke er i kjernen, som en Claude i en annen kjerne.
    let pid = std::process::id();
    let samtale = "22222222-2222-2222-2222-222222222222";
    fs::write(m.konfig.join(format!("sessions/{pid}.json")), format!(r#"{{"sessionId":"{samtale}","kind":"interactive","updatedAt":1}}"#)).unwrap();

    let ut = m.nerdr(&kjerne.socket, &["ny", "--fortsett", samtale]);

    assert!(!ut.status.success());
    assert!(tekst(&ut).contains(&format!("samtalen {samtale} kjører alt, i en annen kjerne")), "{}", tekst(&ut));
    assert_eq!(m.json(&kjerne.socket, &["liste", "--json"])["sesjoner"], serde_json::json!([]));
}
