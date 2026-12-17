//! `nerdr-tui --help`: tastene og merkene i TUI-et. `nerdr --help` har dem
//! også til 11.

use crate::grupper::MERKER;
use crate::prefiks::{PREFIKS_VARIABEL, Prefiks};

/// I agentlista. Alt annet er etter prefikset, eller en knapp.
pub const TASTER: [(&str, &str); 6] = [
    ("↑↓  k j", "flytt i agentlista"),
    ("⏎", "vis sesjonen og gå inn i den"),
    ("←→  h l", "brett prosjektet sammen og ut"),
    ("esc", "tilbake dit du var"),
    ("klikk", "gå inn"),
    ("C-c", "avslutt"),
];

/// Etter prefikset, fra lista og fra panen.
pub const PREFIKSTASTER: [(&str, &str); 17] = [
    (":", "handlinger: alt nerdr kan gjøre"),
    ("f", "ny sesjon"),
    ("F", "ny chat, uten prosjekt"),
    ("r", "hent samtale"),
    ("c", "ny fane med skall"),
    ("n p", "neste og forrige fane"),
    ("0-9", "fanen med det nummeret"),
    ("l", "siste fane"),
    ("&", "stopp fanen"),
    ("[", "kopimodus: hjkl w b e, v og V marker, y kopier"),
    ("( )", "forrige og neste sesjon"),
    ("$", "nytt navn på sesjonen"),
    ("b", "agentlista som stripe, og tilbake"),
    ("u", "innstillinger"),
    ("w s", "tilbake til agentlista"),
    ("d", "avslutt"),
    ("?", "hjelp"),
];

pub fn tekst() -> String {
    let mut ut = String::from("nerdr-tui, TUI-et til nerdr. Start det med nerdr --tui.\n\nI agentlista:\n");
    for (tast, hva) in TASTER {
        ut += &format!("  {tast:<9}{hva}\n");
    }
    ut += &match Prefiks::fra_miljø() {
        Some(prefiks) => format!("\nEtter prefikset, {} fra {PREFIKS_VARIABEL}:\n", prefiks.navn()),
        None => format!("\nEtter prefikset, C-b eller fra {PREFIKS_VARIABEL}:\n"),
    };
    for (tast, hva) in PREFIKSTASTER {
        ut += &format!("  {tast:<9}{hva}\n");
    }
    ut += "\nI en terminal går alle taster, også esc og C-c, til programmet. Prefikset og w tar deg\nut, og prefikset to ganger sender prefikset.\n";
    ut += "\nMerker:\n";
    for (merke, hva) in MERKER {
        ut += &format!("  {}  {hva}\n", merke.glyph());
    }
    ut
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn hjelpen_har_tastene_og_merkene() {
        let tekst = tekst();
        assert!(tekst.contains("flytt i agentlista"));
        assert!(tekst.contains("nytt navn på sesjonen"));
        assert!(tekst.contains("◌  starter"));
    }
}
