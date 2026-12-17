//! Fasiten for `liste`, `liste --json` og `samtaler --json`: det kommandoene
//! skriver for `fasit/fixture.json`, lagret under `fasit/`. Endres utdataene, skal
//! det være bestemt, og da skrives fasiten på nytt med `NERDR_FASIT=skriv cargo test`.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use nerdr_core_protocol::terminal::ListResult;
use nerdr_client::claude_code::ClaudeCode;
use nerdr_client::roster::Roster;
use nerdr_client::time::Timestamp;
use serde_json::Value;

use crate::kommandoer::{liste_ut, samtaler_ut};

/// Står for mappa fixturen bygges i, så fasiten er lik på alle maskiner.
const ROT: &str = "$ROT";

struct Fixture {
    rot: PathBuf,
    roster: Roster,
}

impl Fixture {
    /// `started: 0` blir nå, så en Claude som starter, er med uten at tiden står
    /// i fasiten.
    fn bygg(navn: &str) -> Fixture {
        let rot = std::env::temp_dir().join(format!("nerdr-fasit-{}-{navn}", std::process::id()));
        let _ = fs::remove_dir_all(&rot);
        let tekst = fs::read_to_string(fasit().join("fixture.json")).unwrap().replace(ROT, &rot.display().to_string());
        let fixture: Value = serde_json::from_str(&tekst).unwrap();

        let mut liste: ListResult = serde_json::from_value(fixture["terminal_list"].clone()).unwrap();
        for t in liste.terminals.iter_mut().filter(|t| t.started == 0) {
            t.started = Timestamp::now().millis();
        }
        let registeret = rot.join("claude/sessions");
        fs::create_dir_all(&registeret).unwrap();
        for (pid, oppføring) in fixture["registry"].as_object().unwrap() {
            fs::write(registeret.join(format!("{pid}.json")), oppføring.to_string()).unwrap();
        }
        for t in fixture["transcripts"].as_array().unwrap() {
            let prosjekt = rot.join("claude/projects").join(t["project"].as_str().unwrap());
            fs::create_dir_all(&prosjekt).unwrap();
            let sti = prosjekt.join(format!("{}.jsonl", t["id"].as_str().unwrap()));
            let linjer: Vec<String> = t["lines"].as_array().unwrap().iter().map(Value::to_string).collect();
            fs::write(&sti, linjer.join("\n") + "\n").unwrap();
            let endret = UNIX_EPOCH + Duration::from_millis(t["modified"].as_u64().unwrap());
            File::options().write(true).open(&sti).unwrap().set_modified(endret).unwrap();
        }
        for r in fixture["repos"].as_array().unwrap() {
            let git = Path::new(r["folder"].as_str().unwrap()).join(".git");
            fs::create_dir_all(&git).unwrap();
            fs::write(git.join("HEAD"), format!("{}\n", r["head"].as_str().unwrap())).unwrap();
        }
        for mappe in fixture["folders"].as_array().unwrap() {
            fs::create_dir_all(mappe.as_str().unwrap()).unwrap();
        }
        let claude_code = ClaudeCode::at(rot.join("claude"));
        let mut roster = Roster::default();
        roster.replace(&liste, &|pid| claude_code.registered(pid));
        Fixture { rot, roster }
    }

    fn claude_code(&self) -> ClaudeCode {
        ClaudeCode::at(self.rot.join("claude"))
    }

    fn uten_rot(&self, ut: &str) -> String {
        ut.replace(&self.rot.display().to_string(), ROT)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.rot);
    }
}

fn fasit() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fasit")
}

fn sjekk(fil: &str, ut: &str) {
    let sti = fasit().join(fil);
    if std::env::var("NERDR_FASIT").as_deref() == Ok("skriv") {
        fs::write(&sti, ut).unwrap();
        return;
    }
    let fasiten = fs::read_to_string(&sti).unwrap_or_default();
    assert!(
        ut == fasiten,
        "{fil} er ikke lik fasiten. Er endringen bestemt, kjør NERDR_FASIT=skriv cargo test og se diffen i git.\n\
         Fikk:\n{ut}\nFasiten:\n{fasiten}"
    );
}

#[test]
fn liste_er_lik_fasiten() {
    let f = Fixture::bygg("liste");
    sjekk("liste.txt", &f.uten_rot(&liste_ut(&f.roster, false)));
}

#[test]
fn liste_json_er_lik_fasiten() {
    let f = Fixture::bygg("liste-json");
    let ut: Value = serde_json::from_str(&f.uten_rot(&liste_ut(&f.roster, true))).unwrap();
    sjekk("liste.json", &format!("{}\n", serde_json::to_string_pretty(&ut).unwrap()));
}

#[test]
fn samtaler_json_er_lik_fasiten() {
    let f = Fixture::bygg("samtaler-json");
    let ut: Value = serde_json::from_str(&f.uten_rot(&samtaler_ut(&f.roster, &f.claude_code(), true))).unwrap();
    sjekk("samtaler.json", &format!("{}\n", serde_json::to_string_pretty(&ut).unwrap()));
}
