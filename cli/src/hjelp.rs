//! `nerdr --help`.

use nerdr_client::agent::Badge;
use nerdr_client::search::{ROOTS_VARIABLE, roots_value};

pub const OM: &str = "Claude-sesjonene dine i nerdr-core. nerdr-app viser dem som kort ved siden av hverandre, \
og du kan gå inn i dem og skrive.";

/// Merkene i agentlista, i appen og i `nerdr liste`.
pub const MERKER: [(Badge, &str); 5] = [
    (Badge::Asking, "spør om noe"),
    (Badge::Unread, "ferdig, og venter på deg"),
    (Badge::Working, "jobber"),
    (Badge::Seen, "ledig, du har gått ut av den"),
    (Badge::Starting, "starter"),
];

/// Det viktigste i appen. Alle tastene står under Cmd+? der.
pub const APPTASTER: [(&str, &str); 9] = [
    ("Cmd+N", "ny Claude i en mappe"),
    ("Cmd+Shift+N", "ny chat, uten prosjekt"),
    ("Cmd+R", "fortsett en tidligere samtale"),
    ("Cmd+E", "søk i sesjonene"),
    ("Cmd+T", "nytt skall ved siden av Claude-en"),
    ("Cmd+D", "diffen til mappa"),
    ("Cmd+S", "skjul eller vis agentlista"),
    ("Cmd+1–9", "kort nummer 1–9"),
    ("Cmd+?", "alle tastene"),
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
         nerdr kjerner [--alle] [--json]   kjernene, med navn, tilstand og antall terminaler\n       \
         nerdr ny <mappe> [--json]         start en Claude i mappa\n       \
         nerdr ny --chat                   start en Claude uten prosjekt\n       \
         nerdr ny --fortsett <id> [mappe]  fortsett en samtale, i mappa den hørte til\n       \
         nerdr ny … --navn <navn>          med et navn, som claude -n\n       \
         nerdr ny … --modell <modell>      med en modell, som claude --model\n       \
         nerdr ny … -- <prompt>            med den første meldingen\n       \
         nerdr les <terminal>              skjermen til en Claude, med --linjer <n> også det over\n       \
         nerdr send <terminal> <tekst>     send en melding til en Claude\n       \
         nerdr vent <terminal>             vent på svaret på meldingen din, og skriv det\n       \
         nerdr diff [mappe | pr-lenke]     vis diffen i nerdr-app, med kommentarer til Claude-en her\n       \
         nerdr oppgrader [--ja]            bytt til kjernen som kom med nerdr, og start Claude-ene på nytt\n\n  \
         --json         JSON i stedet for tekst, med et versjonsfelt\n  \
         --kjerne <k>   kjernen kommandoen gjelder, med id eller navn. Uten den er det kjernen\n                 \
         terminalen hører til i nerdr, og ellers den ene som finnes\n  \
         -h, --help     denne hjelpen\n  \
         -v, --version  versjonen\n\n\
         I nerdr-app:\n",
        versjon()
    );
    for (tast, hva) in APPTASTER {
        ut += &format!("  {tast:<12}{hva}\n");
    }
    ut += "\nTastene i TUI-et står i `nerdr-tui --help` og under ? i TUI-et.\n";
    ut += "\nMerker:\n";
    for (merke, hva) in MERKER {
        ut += &format!("  {}  {hva}\n", merke.glyph());
    }
    ut += &format!(
        "\n{BARE_KJERNEN}\nMappene er de du har brukt, og de under {} ({ROOTS_VARIABLE}). Flere mapper settes kolonseparert, som {ROOTS_VARIABLE}=~/git:~/kode.\n",
        roots_value()
    );
    ut
}

#[cfg(test)]
mod tester {
    /// `scripts/release.sh` setter begge, og Claude Code henter pluginen på nytt bare når versjonen endres.
    #[test]
    fn pluginen_har_versjonen_til_nerdr() {
        let fil = concat!(env!("CARGO_MANIFEST_DIR"), "/../plugin/.claude-plugin/plugin.json");
        let plugin: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fil).unwrap()).unwrap();
        assert_eq!(plugin["version"], env!("CARGO_PKG_VERSION"));
    }
}
