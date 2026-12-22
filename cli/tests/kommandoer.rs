//! Kommandoene mot en isolert kjerne, med `falsk-claude.sh` som Claude.

#[path = "../../client/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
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
        self.nerdr_fra(socket, None, args)
    }

    /// Som en Claude i terminalen `fra`, eller utenfor nerdr.
    fn nerdr_fra(&self, socket: &Path, fra: Option<&str>, args: &[&str]) -> Output {
        self.kommando(socket, fra, args).output().unwrap()
    }

    fn kommando(&self, socket: &Path, fra: Option<&str>, args: &[&str]) -> Command {
        let mut kommando = Command::new(env!("CARGO_BIN_EXE_nerdr"));
        match fra {
            Some(fra) => kommando.env("NERDR_CORE_TERMINAL", fra),
            None => kommando.env_remove("NERDR_CORE_TERMINAL"),
        };
        kommando
            .args(args)
            .env("NERDR_CORE_SOCKET", socket)
            // Ingen test skal starte en kjerne selv.
            .env("NERDR_CORE", "/finnes/ikke/nerdr-core")
            .env("CLAUDE_CONFIG_DIR", &self.konfig)
            .env("SHELL", &self.skall);
        kommando
    }

    fn json(&self, socket: &Path, args: &[&str]) -> Value {
        let ut = self.nerdr(socket, args);
        assert!(ut.status.success(), "{}", String::from_utf8_lossy(&ut.stderr));
        serde_json::from_slice(&ut.stdout).unwrap()
    }
}

impl Miljø {
    /// Claude Code skriver registerfila på pid-en til forgrunnsprosessen.
    fn registrer(&self, kjerne: &IsolatedCore, id: &str, samtale: &str) {
        let (mut link, mottaker) = kjerne.connect();
        let kall = link.call_value("terminal.get", serde_json::json!({ "id": id })).unwrap();
        let svar = wait_for(&mottaker, |m| match m {
            Message::Reply { id: i, result } if *i == kall => Some(result.clone().expect("terminal.get feilet")),
            _ => None,
        });
        let pid = svar["foreground"]["pid"].as_u64().or(svar["pid"].as_u64()).unwrap();
        fs::write(self.konfig.join(format!("sessions/{pid}.json")), format!(r#"{{"sessionId":"{samtale}","updatedAt":1}}"#)).unwrap();
    }

    /// En tur i samtalen, slik Claude Code skriver den: meldingen, svaret og `turn_duration`.
    fn tur_i_samtalen(&self, samtale: &str, melding: &str, svar: &str) {
        let prosjekt = self.konfig.join("projects/-prosjekt");
        fs::create_dir_all(&prosjekt).unwrap();
        let linjer = [
            serde_json::json!({ "type": "user", "message": { "content": melding } }),
            serde_json::json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": svar }] } }),
            serde_json::json!({ "type": "system", "subtype": "turn_duration", "durationMs": 700 }),
        ];
        let mut fil = fs::OpenOptions::new().create(true).append(true).open(prosjekt.join(format!("{samtale}.jsonl"))).unwrap();
        for linje in linjer {
            writeln!(fil, "{linje}").unwrap();
        }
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

    let samtale = "11111111-1111-1111-1111-111111111111";
    m.registrer(&kjerne, id, samtale);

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

#[test]
fn send_og_vent_gir_svaret_også_når_bare_bakgrunnsjobber_går() {
    let m = Miljø::ny("vent");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");
    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json", "--", "status=idle"]);
    let id = ny["terminal"].as_str().unwrap();
    vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["tilstand"] == "klar");
    let samtale = "22222222-2222-2222-2222-222222222222";
    m.registrer(&kjerne, id, samtale);
    m.tur_i_samtalen(samtale, "halla", "Svaret er 42.\n\nMer under.");

    let klar = m.nerdr(&kjerne.socket, &["vent", id]);
    assert_eq!(tekst(&klar), format!("{id} er klar. Svaret:\n\nSvaret er 42.\n\nMer under.\n"));

    let sendt = m.nerdr(&kjerne.socket, &["send", id, "status:working:msg=MSBzaGVsbCBzdGlsbCBydW5uaW5n"]);
    assert!(sendt.status.success(), "{}", tekst(&sendt));
    let bakgrunn = m.nerdr(&kjerne.socket, &["vent", id, "--tidsgrense", "10"]);
    assert!(tekst(&bakgrunn).starts_with(&format!("{id} er klar.")), "{}", tekst(&bakgrunn));

    m.nerdr(&kjerne.socket, &["send", id, "status:working"]);
    vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["tilstand"] == "jobber");
    let jobber = m.nerdr(&kjerne.socket, &["vent", id, "--tidsgrense", "0"]);
    assert!(!jobber.status.success());
    assert_eq!(tekst(&jobber), format!("nerdr: {id} var ikke ferdig etter 0 s\n"));
}

#[test]
fn send_sier_nei_til_en_som_spør_og_til_din_egen_terminal() {
    let m = Miljø::ny("send");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");
    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json"]);
    let id = ny["terminal"].as_str().unwrap();
    vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["merke"] == "spør");

    let spør = m.nerdr(&kjerne.socket, &["send", id, "ja"]);
    let egen = m.nerdr_fra(&kjerne.socket, Some(id), &["send", id, "hei"]);
    let ukjent = m.nerdr(&kjerne.socket, &["send", "t99", "hei"]);
    let skjermen = m.nerdr(&kjerne.socket, &["les", id]);
    let venter = m.nerdr(&kjerne.socket, &["vent", id]);

    assert!(tekst(&spør).contains(&format!("{id} spør om noe")), "{}", tekst(&spør));
    assert!(tekst(&egen).contains(&format!("{id} er din egen terminal")), "{}", tekst(&egen));
    assert!(tekst(&ukjent).contains("fant ingen terminal t99"), "{}", tekst(&ukjent));
    assert!(tekst(&skjermen).contains("Do you want to proceed?"), "{}", tekst(&skjermen));
    assert!(tekst(&venter).starts_with(&format!("{id} spør om noe. Skjermen:")), "{}", tekst(&venter));
    assert!(!tekst(&m.nerdr(&kjerne.socket, &["les", id])).contains("ja"));
}

#[test]
fn en_melding_fra_en_claude_får_avsenderen_foran() {
    let m = Miljø::ny("fra");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");
    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json", "--", "status=idle"]);
    let id = ny["terminal"].as_str().unwrap();
    vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["tilstand"] == "klar");

    let sendt = m.nerdr_fra(&kjerne.socket, Some("t77"), &["send", id, "to\nlinjer"]);

    assert_eq!(tekst(&sendt), format!("Sendt til {id}. `nerdr vent {id}` venter på svaret.\n"));
    let start = Instant::now();
    while !tekst(&m.nerdr(&kjerne.socket, &["les", id])).contains("[nerdr from t77] to") {
        assert!(start.elapsed() < Duration::from_secs(10), "{}", tekst(&m.nerdr(&kjerne.socket, &["les", id])));
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn vent_venter_på_svaret_på_din_melding_også_når_den_står_i_kø() {
    let m = Miljø::ny("ko");
    let kjerne = IsolatedCore::start();
    let mappe = m.mappe("prosjekt");
    let ny = m.json(&kjerne.socket, &["ny", mappe.to_str().unwrap(), "--json", "--", "status=idle"]);
    let id = ny["terminal"].as_str().unwrap();
    vent_på_liste(&m, &kjerne.socket, |l| l["sesjoner"][0]["tilstand"] == "klar");
    let samtale = "33333333-3333-3333-3333-333333333333";
    m.registrer(&kjerne, id, samtale);
    m.tur_i_samtalen(samtale, "en annen oppgave", "Ferdig med den andre oppgaven.");

    let venter = m.kommando(&kjerne.socket, Some("t77"), &["vent", id, "--tidsgrense", "20"]).stdout(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    m.tur_i_samtalen(samtale, "[nerdr from t77] Hva er 17 ganger 23?", "391");

    let ut = venter.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&ut.stdout), format!("{id} er klar. Svaret:\n\n391\n"));
}
