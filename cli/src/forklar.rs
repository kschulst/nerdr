//! `nerdr forklar`: hvordan nerdr brukes, skrevet for en agent som skal
//! forklare det for brukeren eller gjøre noe for dem. Skillen i
//! `skill/nerdr` er valgfri og handler om å styre andre Claude-er, så det
//! agenten vet om å bruke nerdr, er det den leser her, via pekeren i
//! `nerdr --help`.

use nerdr_client::search::{ROOTS_VARIABLE, roots_value};

use crate::hjelp::MERKER;

/// Det brukeren vil, med musen og med tastaturet. Musen står først, for de
/// fleste kan ikke tastene.
const OFTEST: [(&str, &str, &str); 19] = [
    ("Starte en ny Claude", "knappen for ny sesjon øverst i agentlista, søk fram mappa og trykk ⏎", "Cmd+N"),
    ("Spørre om noe uten et prosjekt", "", "Cmd+Shift+N"),
    ("Fortsette en tidligere samtale", "", "Cmd+R"),
    ("Finne en sesjon", "", "Cmd+E"),
    ("Se på en Claude", "klikk på kortet i agentlista", "Cmd+↑, Cmd+↓ i agentlista"),
    ("Gå inn og skrive", "klikk i kortet", ""),
    ("Neste kort i vinduet", "klikk i kortet", "Cmd+H J K L, eller Cmd+piler"),
    ("Hoppe til et kort", "klikk på raden i agentlista", "Cmd+1–9"),
    ("Stoppe en Claude og alt ved siden av den", "hold musen over raden i agentlista og klikk ×", ""),
    ("Stoppe en terminal ved siden av Claude-en", "hold musen over kortet og klikk ×", "Cmd+W"),
    ("Nytt skall ved siden av Claude-en", "hold musen over kortet og klikk +", "Cmd+T"),
    ("Se endringene i mappa", "", "Cmd+D"),
    ("Skjule eller vise agentlista", "knappen ved siden av lista", "Cmd+S"),
    ("Bare ett kort på skjermen, eller alle igjen", "knappen ved siden av lista", "Cmd+Enter"),
    ("Kopiere tekst", "dra over teksten, og trykk Cmd+C. Sporer programmet musen, holder du Shift", "Cmd+C"),
    ("Større eller mindre skrift", "", "Cmd+plus, Cmd+minus, Cmd+0"),
    ("Se et bilde Claude har fått eller skrevet stien til", "hold musen over lenken, og Cmd+klikk for å åpne det. Lenkene fra Claude Code slås av i innstillingene og gjelder Claude-er som startes etterpå", ""),
    ("Innstillinger og alle tastene", "", "Cmd+, og Cmd+?"),
    ("Et eget område, så det som venter i de andre, ikke vises", "høyreklikk i agentlista og velg Nytt område …", ""),
];

pub fn tekst() -> String {
    let merker: Vec<String> = MERKER.iter().map(|(m, hva)| format!("- {} {hva}", m.glyph())).collect();
    let mut ut = format!(
        "# nerdr, forklart for en agent

Brukeren spør hvordan nerdr fungerer, hva de kan gjøre i nerdr, eller hvordan
de gjør noe bestemt der. Svar med det de vil få til, og hvordan.

## Slik svarer du

- Forklar hva brukeren får til, ikke hvordan nerdr virker.
- Nevn knappen eller musen først, og tasten som et alternativ, som «Klikk
  på knappen for ny sesjon øverst i agentlista, eller trykk Cmd+N.» Mange bruker bare musen.
- Tastene er for Mac: Cmd er tasten ved siden av mellomrom.
- Unngå ord som pane, socket, kjerne og prefiks, med mindre brukeren
  bruker dem selv. Si Claude, agentliste, fane og terminal.
- Svar på det brukeren spurte om. Tabellen under er for deg, ikke for å gjentas.

## Hva nerdr er

nerdr viser alle Claude-ene til brukeren i agentlista til venstre. Den som er
valgt, vises til høyre, og brukeren går inn i den og skriver som vanlig.
Agentlista viser hvem som spør om noe, hvem som er ferdige og venter, og hvem som jobber,
så brukeren ser hvem som trenger dem. Claude-ene kjører videre når nerdr lukkes,
og er der neste gang.

nerdr er en app, som åpnes fra Spotlight eller med `nerdr` i en terminal.
Bare Claude-er som er startet i nerdr, vises, ikke de i en vanlig terminalfane.
Hver Claude har et kort, og skall ved siden av den får egne kort. Cmd+? i appen
viser alle tastene. TUI-et, `nerdr --tui` i en vanlig terminalfane, har egne taster,
som står i `nerdr-tui --help`.

Merkene i agentlista:

{}

## Det brukeren gjør oftest

| Brukeren vil | Med musen | Med tastaturet |
| --- | --- | --- |
",
        merker.join("\n")
    );
    for (hva, mus, taster) in OFTEST {
        ut += &format!("| {hva} | {mus} | {taster} |\n");
    }
    ut += &format!(
        "
## Vanlige spørsmål

- **En Claude vises ikke i agentlista:** den er startet i en vanlig terminalfane.
  Avslutt den der, og fortsett samtalen i nerdr med «fortsett en samtale» (Cmd+R).
- **Mappene i velgeren:** velgeren søker i mappene brukeren har brukt Claude
  i, og i alle mappene under {mapper}, utenom skjulte mapper og det som er
  bygget. Mappene settes i skallets oppstartsfil, kolonseparert:
  `export {mapper_variabel}=~/git:~/kode`.
- **Stoppe alle Claude-ene:** `nerdr-core stop <id>` for hver av dem i `nerdr-core ls`. Spør brukeren først.
- **Flere terminaler ved siden av hverandre:** hver terminal i en sesjon har et kort
  og står ved siden av de andre. Cmd+T starter et skall.
- **Endre taster:** de kan ikke bindes om.
- **Områder:** hvert område har sin egen kjerne, med navnet på området. Navnet øverst
  i agentlista bytter mellom dem, og × i lista over dem lukker et og stopper Claude-ene i det.

## Det du kan gjøre selv

- `nerdr ny <mappe>` starter en Claude i mappa, som «+ ny sesjon», og brukeren
  ser den i agentlista med en gang. `--navn \"<navn>\" -- \"<prompt>\"` gir den et
  navn i agentlista og oppgaven som første melding, og `--modell <modell>` velger
  modellen. `nerdr ny --chat` starter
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
- Kommandoene gjelder kjernen du kjører i. Har brukeren flere områder og du
  står utenfor nerdr, si hvilken med `--kjerne <navn eller id>`. `nerdr kjerner`
  lister dem.
- Endre ikke skallets oppstartsfil uten å spørre brukeren.

## Feil og ønsker

Sitter brukeren fast, gjør nerdr noe rart, eller vil de ha noe annerledes, si
at de kan lage en issue på https://github.com/nicolayro/nerdr/issues. Lag den
ikke selv.
",
        mapper = roots_value(),
        mapper_variabel = ROOTS_VARIABLE,
    );
    ut
}

#[cfg(test)]
mod tester {
    use super::*;

    #[test]
    fn hver_rad_har_mus_eller_tast() {
        for (hva, mus, taster) in OFTEST {
            assert!(!mus.is_empty() || !taster.is_empty(), "{hva}");
        }
    }

    #[test]
    fn teksten_peker_til_tastene_i_tui_et() {
        assert!(tekst().contains("nerdr-tui --help"));
    }
}
