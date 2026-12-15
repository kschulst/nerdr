//! Det nerdr kan, vist med `?` og `nerdr --help`.

use nerdr_kjerne::merke::Merke;
use ratatui::crossterm::event::KeyCode;

use crate::grupper::glyf;
use nerdr_kjerne::ny;
use crate::taster::{PREFIKS_VARIABEL, Prefiks};

pub const OM: &str = "Claude-sesjonene dine i nerdr-core. Den du velger i agentlista, vises til høyre, \
og du kan gå inn i den og skrive.";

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

/// Tastene etter prefikset, som de er i nerdr, og hva de gjør.
pub type Tast = (&'static [KeyCode], &'static str);

/// Det du trenger først, i `?`. Resten står i handlingene bak `:`.
pub const OVERSIKT: [(&str, &[Tast]); 2] = [
    (
        "Sesjoner",
        &[
            (&[KeyCode::Char('f')], "ny sesjon"),
            (&[KeyCode::Char('r')], "hent samtale"),
            (&[KeyCode::Char('('), KeyCode::Char(')')], "forrige og neste"),
            (&[KeyCode::Char('w')], "tilbake til agentlista"),
        ],
    ),
    (
        "Faner",
        &[
            (&[KeyCode::Char('c')], "ny fane med skall"),
            (&[KeyCode::Char('n'), KeyCode::Char('p')], "neste og forrige"),
            (&[KeyCode::Char('&')], "stopp fanen"),
        ],
    ),
];

pub const MERKER: [(Merke, &str); 5] = [
    (Merke::Spør, "spør om noe"),
    (Merke::Ulest, "ferdig, og venter på deg"),
    (Merke::Jobber, "jobber"),
    (Merke::Sett, "ledig, du har gått ut av den"),
    (Merke::Starter, "starter"),
];

/// Branchen bygget er fra, når det ikke er main.
fn branch() -> Option<&'static str> {
    Some(env!("NERDR_BRANCH")).filter(|b| !b.is_empty())
}

pub fn versjon() -> String {
    match branch() {
        None => env!("CARGO_PKG_VERSION").into(),
        Some(branch) => format!("{} {branch}", env!("CARGO_PKG_VERSION")),
    }
}

pub const BARE_KJERNEN: &str = "Bare Claude som kjører i nerdr-core, vises.";

pub fn mapper() -> String {
    format!("Mappene er de du har brukt, og de under {} ({}).", ny::mapper(), ny::MAPPER_VARIABEL)
}

pub fn tekst() -> String {
    let mut ut = format!(
        "nerdr {}\n{OM}\n\n\
         Er du en agent som skal forklare nerdr for brukeren, hjelpe dem med å gjøre\n\
         noe i nerdr eller melde fra om en feil? Kjør `nerdr forklar` først.\n\n\
         bruk: nerdr                             åpne nerdr-app\n       \
         nerdr --tui                       TUI-et, i en vanlig terminalfane\n       \
         nerdr forklar                     hvordan nerdr brukes, skrevet for en agent\n       \
         nerdr liste [--json]              Claude-ene i kjernen, med tilstand og terminal\n       \
         nerdr samtaler [--json]           tidligere samtaler, nyest først, med id\n       \
         nerdr ny <mappe> [--json]         start en Claude i mappa\n       \
         nerdr ny --chat                   start en Claude uten prosjekt\n       \
         nerdr ny --fortsett <id> [mappe]  fortsett en samtale, i mappa den hørte til\n       \
         nerdr ny … --navn <navn>          med et navn, som claude -n\n       \
         nerdr ny … -- <prompt>            med den første meldingen\n       \
         nerdr diff [mappe | pr-lenke]     vis diffen i nerdr-app, med kommentarer til Claude-en her\n       \
         nerdr oppgrader [--ja]            bytt til kjernen som kom med nerdr, og start Claude-ene på nytt\n\n  \
         --json         JSON i stedet for tekst, med et versjonsfelt\n  \
         -h, --help     denne hjelpen\n  \
         -v, --version  versjonen\n\n\
         I agentlista i TUI-et:\n",
        versjon()
    );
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
        ut += &format!("  {}  {hva}\n", glyf(merke));
    }
    ut += &format!(
        "\n{BARE_KJERNEN}\n{}\nFlere mapper settes kolonseparert, som {}=~/git:~/kode.\n",
        mapper(),
        ny::MAPPER_VARIABEL
    );
    ut
}
