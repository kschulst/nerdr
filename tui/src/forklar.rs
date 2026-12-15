//! `nerdr forklar`: hvordan nerdr brukes, skrevet for en agent som skal
//! forklare det for brukeren eller gjøre noe for dem. Skillen i
//! `skill/nerdr` er valgfri og handler om å styre andre Claude-er, så det
//! agenten vet om å bruke nerdr, er det den leser her, via pekeren i
//! `nerdr --help`.

use crate::grupper::glyf;
use crate::hjelp::MERKER;
use nerdr_kjerne::ny;
use crate::taster::{PREFIKS_VARIABEL, Prefiks};

enum Tast {
    /// Etter prefikset, som i `hjelp::PREFIKSTASTER`.
    Prefiks(&'static str),
    Egen(&'static str),
}

use Tast::{Egen, Prefiks as P};

/// Det brukeren vil, med musen og med tastaturet. Musen står først, for de
/// fleste kan ikke tastene.
const OFTEST: [(&str, &str, &[Tast]); 19] = [
    ("Starte en ny Claude", "«+ ny sesjon» øverst i agentlista, søk fram mappa og trykk ⏎", &[P("f")]),
    ("Spørre om noe uten et prosjekt", "", &[P("F")]),
    ("Fortsette en tidligere samtale", "", &[P("r")]),
    ("Se på en Claude", "klikk på kortet i agentlista", &[Egen("↑"), Egen("↓")]),
    ("Gå inn og skrive", "klikk på kortet, eller i Claude-en til høyre", &[Egen("⏎")]),
    ("Tilbake til agentlista", "klikk i agentlista", &[P("w")]),
    ("Neste eller forrige Claude", "klikk på kortet i agentlista", &[P(")"), P("(")]),
    ("Gi sesjonen et annet navn", "", &[P("$")]),
    ("Stoppe en Claude og alt ved siden av den", "hold musen over kortet og klikk ×", &[]),
    ("Stoppe en fane", "hold musen over fanen og klikk ×, eller midtklikk", &[P("&")]),
    ("Nytt skall ved siden av Claude-en", "«+» etter fanene øverst", &[P("c")]),
    ("Bytte mellom fanene øverst", "klikk på fanen", &[P("n"), P("p")]),
    ("Kopiere tekst", "dra over teksten, den kopieres når du slipper. Sporer programmet musen, går det ikke", &[P("[")]),
    ("Bredere eller smalere agentliste", "dra i streken mellom agentlista og Claude-en", &[]),
    ("Agentlista som en stripe med bare tegnene, og tilbake", "dobbeltklikk på streken", &[P("b")]),
    ("Endre utseendet", "", &[P("u")]),
    ("Finne alt nerdr kan gjøre", "", &[P(":")]),
    ("Hjelp", "«hjelp»", &[P("?")]),
    ("Avslutte nerdr", "«lukk nerdr». Claude-ene kjører videre", &[Egen("C-c i agentlista"), P("d")]),
];

/// Prefikset fra `NERDR_PREFIKS`, ellers `C-b`.
fn prefiks() -> String {
    Prefiks::fra_miljø().unwrap_or_default().navn()
}

fn taster(taster: &[Tast], prefiks: &str) -> String {
    let tekst: Vec<String> = taster
        .iter()
        .map(|t| match t {
            P(navn) => format!("{prefiks} {navn}"),
            Egen(tast) => tast.to_string(),
        })
        .collect();
    tekst.join(", ")
}

pub fn tekst() -> String {
    let p = prefiks();
    let merker: Vec<String> = MERKER.iter().map(|(m, hva)| format!("- {} {hva}", glyf(*m))).collect();
    let mut ut = format!(
        "# nerdr, forklart for en agent

Brukeren spør hvordan nerdr fungerer, hva de kan gjøre i nerdr, eller hvordan
de gjør noe bestemt der. Svar med det de vil få til, og hvordan.

## Slik svarer du

- Forklar hva brukeren får til, ikke hvordan nerdr virker.
- Nevn knappen eller musen først, og tasten som et alternativ, som «Klikk
  «+ ny sesjon» øverst i agentlista, eller trykk {p} f.» Mange bruker bare musen.
- Første gang du nevner en tast: «{p} f» betyr trykk {p}, slipp, og trykk f.
- Unngå ord som pane, socket, kjerne og prefiks, med mindre brukeren
  bruker dem selv. Si Claude, agentliste, fane og terminal.
- Svar på det brukeren spurte om. Tabellen under er for deg, ikke for å gjentas.

## Hva nerdr er

nerdr viser alle Claude-ene til brukeren i agentlista til venstre. Den som er
valgt, vises til høyre, og brukeren går inn i den og skriver som vanlig.
Agentlista viser hvem som spør om noe, hvem som er ferdige og venter, og hvem som jobber,
så brukeren ser hvem som trenger dem. Claude-ene kjører videre når nerdr lukkes,
og er der neste gang.

nerdr er en app, som åpnes fra Spotlight eller med `nerdr` i en terminal. Det
som står her, gjelder TUI-et, `nerdr --tui` i en vanlig terminalfane, med den
samme lista. Tastene i appen står på https://github.com/nicolayro/nerdr#taster.
Bare Claude-er som er startet i nerdr, vises, ikke de i en vanlig terminalfane.
Hver Claude har en fane for seg, og skall ved siden av den får egne faner øverst.

Tastene går til programmet i fanen, også esc og C-c. Veien ut til agentlista er
{p} w, og esc i agentlista tar brukeren tilbake dit de var.

Merkene i agentlista:

{}

## Det brukeren gjør oftest

| Brukeren vil | Med musen | Med tastaturet |
| --- | --- | --- |
",
        merker.join("\n")
    );
    for (hva, mus, t) in OFTEST {
        ut += &format!("| {hva} | {mus} | {} |\n", taster(t, &p).replace('|', "\\|"));
    }
    ut += &format!(
        "
## Vanlige spørsmål

- **En Claude vises ikke i agentlista:** den er startet i en vanlig terminalfane.
  Avslutt den der, og fortsett samtalen i nerdr med «hent samtale» ({p} r).
- **Mappene i velgeren:** velgeren søker i mappene brukeren har brukt Claude
  i, og i alle mappene under {mapper}, utenom skjulte mapper og det som er
  bygget. Mappene settes i skallets oppstartsfil, kolonseparert:
  `export {mapper_variabel}=~/git:~/kode`.
- **En annen tast enn {p}:** `export {PREFIKS_VARIABEL}=<tast>`, som C-s eller
  C-Space, i skallets oppstartsfil. Uten den gjelder C-b.
- **Stoppe alle Claude-ene:** `nerdr-core stop <id>` for hver av dem i `nerdr-core ls`. Spør brukeren først.
- **Dele skjermen i to:** nerdr har ingen splitter. Hver Claude har faner, og {p} c
  starter et skall i en ny fane.
- **Endre taster:** de kan ikke bindes om. Bare prefikset kan endres.

## Det du kan gjøre selv

- `nerdr ny <mappe>` starter en Claude i mappa, som «+ ny sesjon», og brukeren
  ser den i agentlista med en gang. `--navn \"<navn>\" -- \"<prompt>\"` gir den et
  navn i agentlista og oppgaven som første melding. `nerdr ny --chat` starter
  en Claude uten prosjekt, i en egen mappe for chat.
- `nerdr samtaler` viser tidligere samtaler med id, og `nerdr ny --fortsett <id>`
  fortsetter én i mappa den hørte til.
- `nerdr liste --json` viser Claude-ene. `merke` er `spør` når en spør om noe,
  `ulest` når den er ferdig og venter, `starter` når nerdr nettopp har startet
  den og den ikke har meldt noen status, og `jobber` eller `sett` ellers.
- `nerdr diff` viser endringene i mappa du står i, i nerdr-app i stedet for
  terminalen din. `nerdr diff <mappe>` viser en annen mappe, og
  `nerdr diff <lenke til en PR på GitHub>` viser PR-en fra en lokal klone.
  Kommentarene brukeren skriver i diffen, kommer til deg som meldinger. Bruk
  det når brukeren vil se over endringene eller reviewe en PR sammen med deg.
- Endre ikke skallets oppstartsfil uten å spørre brukeren.

## Feil og ønsker

Sitter brukeren fast, gjør nerdr noe rart, eller vil de ha noe annerledes, si
at de kan lage en issue på https://github.com/nicolayro/nerdr/issues. Lag den
ikke selv.
",
        mapper = ny::mapper(),
        mapper_variabel = ny::MAPPER_VARIABEL,
    );
    ut
}

#[cfg(test)]
mod tester {
    use super::*;
    use crate::hjelp::PREFIKSTASTER;

    #[test]
    fn hver_prefikstast_står_i_hjelpen() {
        let i_hjelpen: Vec<&str> = PREFIKSTASTER.iter().flat_map(|(t, _)| t.split_whitespace()).collect();
        for (hva, _, taster) in OFTEST {
            for tast in taster {
                if let P(tast) = tast {
                    assert!(i_hjelpen.contains(tast), "{hva}: {tast}");
                }
            }
        }
    }

    #[test]
    fn hver_rad_har_mus_eller_tast() {
        for (hva, mus, taster) in OFTEST {
            assert!(!mus.is_empty() || !taster.is_empty(), "{hva}");
        }
    }

    #[test]
    fn tastene_står_med_prefikset() {
        assert_eq!(taster(&[P(")"), P("(")], "C-a"), "C-a ), C-a (");
        assert_eq!(taster(&[Egen("C-c i agentlista"), P("d")], "C-b"), "C-c i agentlista, C-b d");
    }
}
