# nerdr-app

GUI-klienten til nerdr-core, skrevet med GPUI. Til venstre er terminalene i kjernen,
og klikker du én, vises den til høyre og får tastene.

```
scripts/app.sh          # appen, med det som kjører i kjernen
scripts/app.sh t3       # koble til en terminal som finnes
```

Scriptet bygger kjernen og appen og bruker en egen kjerne (`NERDR_CORE_SESSION=gui`),
så du ikke treffer Claude-ene dine. Åpne den samme terminalen i TUI-en med
`NERDR_CORE_SESSION=gui`. Lukker du vinduet, kjører terminalen videre i kjernen, og
appen blir stående, så et klikk i Dock åpner et nytt vindu med en gang. Cmd+Q avslutter.

`scripts/app-dev.sh` lager `~/Applications/nerdr dev.app`, som starter
`target/release/nerdr-app` mot den vanlige kjernen. `scripts/oppdater-dev.sh` henter
main, bygger release og starter den på nytt. `scripts/pakk-app.sh` lager den
ekte `target/nerdr.app`, med binærene inni, og `scripts/eksempel.sh` åpner den mot
en egen kjerne til skjermbilder. Byggmerket nederst til venstre vises bare utenfor
en bundle. Det som gjenstår før appen kan releases,
står i `docs/release-todo.md`. `app/ikon.png` er tegnet fra `app/ikon.svg`.

Fra Dock leser appen miljøet fra `$SHELL -l -i` i bakgrunnen mens vinduet åpnes, og
terminalene, velgeren og differen får det. `NERDR_FONT` og `NERDR_FONT_SIZE` trengs før
det, så de leses bare fra miljøet appen startes med.

Kortet nederst i lista sier fra om en ny release og om en kjerne fra en annen versjon
(`update.rs`). Det spør bare i appen fra `installer.sh`, og
`NERDR_MOCK_OPPDATERING=1` (eller `=app`, uten ny kjerne, og `=ingen`, uten ny versjon)
viser flyten i et bygg uten å installere eller bytte noe. «Versjonsnotater» under
Oppdateringer i innstillingene viser de siste releasene, også de du har.

Appen er ikke med i `default-members`, så `cargo test` bygger ikke GPUI. Bruk
`cargo test -p nerdr-app` og `cargo clippy -p nerdr-app --all-targets`. CI kjører begge.

På macOS tegner `cargo build -p nerdr-core && cargo test -p nerdr-app --test screenshot -- --ignored`
vinduet med Metal uten å vise det, mot en egen kjerne, og skriver det til
`target/skjermbilder/vindu.png` og med diffen åpen til `diff.png`. Uten `--ignored` hopper testen over, siden CI ikke har GPU.

## Områder

Hvert område er en egen nerdr-core, og vinduet viser ett om gangen, så det som venter i de
andre, vises ikke. Navnet på området du er i står først i feltet øverst i lista, og et
klikk på det åpner lista over områdene, med Nytt område og × for å lukke et. Med bare ett
område står det ingenting der, og det neste lages med Nytt område … i høyreklikkmenyen i
lista. Et dobbeltklikk på et navn i lista gir nytt navn. Å lukke stopper terminalene i
området og så kjernen, og kjernen glemmes, så den forsvinner fra `nerdr kjerner`.

Navnet er kjernens eget (`core.rename`), så kommandoene viser det samme. Kjernen appen startes
mot er alltid den første og kan ikke lukkes. Et nytt område får en kort id (`k3f9a`), og appen
starter alle kjernene i lista når den åpnes, også de med navn som er laget utenfor appen.
`spaces` i innstillingsfila husker rekkefølgen og `space` hvor du var (`workspace.rs`). Kjører
appen mot en testkjerne som `gui`, heter nøkkelen `spaces-gui`.

## Taster

Midlertidige, til prefikstastene fra TUI-en kommer. Tabellen er for macOS. På Linux er
Cmd byttet med Alt, siden skrivebordet tar de fleste Super-tastene. Kopier, lim inn, nytt
skall, stopp terminalen, zoom og avslutt er Ctrl+Shift som i andre Linux-terminaler, og
skrift, innstillinger og lenker er Ctrl. Tastene står i `shortcuts.rs`.

| Tast | |
|---|---|
| Cmd+N | ny Claude i en mappe |
| Cmd+Shift+N | ny chat med oppgaven du skriver, der Claude finner mappene selv |
| Cmd+R | søk i det du og Claude skrev i alle samtalene, med treffene ved siden av. Cmd+E går tilbake til å finne en sesjon, og teksten følger med |
| Cmd+T | nytt skall ved siden av det som vises, i sesjonen du står i |
| Cmd+W | stopp terminalen med tastene, og skallene med den når det er agenten |
| Cmd+Enter | bare kortet med tastene, eller alle igjen |
| Cmd+D | diffen til mappa, eller det `nerdr diff` sist ba om, fra jetdiff, i stedet for Claude-en i kortet, eller tilbake. I et skall gjør den ingenting |
| c eller dobbeltklikk | i diffen: kommentar på linja, som Claude-en får når du trykker Enter |
| Cmd+↓ eller F4 | i diffen: Neovim på linja, i et kort ved siden av. Når du går ut, er du tilbake i diffen |
| Cmd+S | skjul eller vis lista |
| Cmd+G | flatt eller lilla og turkis bak vinduet |
| Cmd+I | vis eller skjul det Claude sa sist, under tittelen på kortet |
| Cmd+E | finn en sesjon på tittel, prosjekt og branch, både de som kjører og de som er lukket. Enter går til den eller fortsetter den. Uten søk står de som kjører først og så de nyeste. Er det ingen treff, søker Enter i samtalene som Cmd+R. Cmd+N i samme popup tar med teksten |
| Cmd+H J K L / Cmd+piler | kortet til venstre, under, over eller til høyre i vinduet. Fra kortet lengst til venstre går et nytt trykk til venstre inn i lista, når den vises |
| I lista: Cmd+↑ ↓ eller Cmd+J K | raden over eller under, som vinduet viser med en gang. Du er i lista så lenge Cmd holdes, og slipper du, er tastene i kortet igjen |
| Cmd+1–9 | kort nummer 1–9 |
| Cmd+plus / Cmd+minus / Cmd+0 | større, mindre eller vanlig skrift |
| Cmd+? | hva merkene på kortene betyr, og tastatursnarveier, delt i sesjoner, agentliste, terminal, vindu, diff og for Claude |
| Cmd+, | innstillinger: skrift, skriftstørrelse, farger, siste melding, gruppering og oppdateringer |
| Cmd+klikk | åpner lenken under musa, som er understreket når Cmd holdes |
| dra | markerer tekst, også forbi kanten, så kortet ruller. Dobbeltklikk tar ordet og trippelklikk linja. Bruker programmet musa, markerer du med Shift |
| Cmd+C | kopierer det som er markert |
| Ctrl+Z | stopper programmet i et skall. En Claude får den ikke, fordi Claude Code ellers stopper seg selv og ingen kan vekke den |
| høyreklikk | meny med kopier, lim inn, lenken under musa, nytt skall og diff, og på et tomt sted i lista ny Claude, ny chat, sesjoner og søk i samtaler. Begge har tastatursnarveier og innstillinger |
| midtklikk | limer inn det som er markert, på Linux fra PRIMARY, der det du markerer i nerdr også havner |
| hjul og styreflate | ruller i historikken. På alternativ skjerm (less, vim) blir de piltaster. Bruker programmet musa, går de dit. Det du skriver, tar deg ned igjen |

Terminalene i en sesjon hører sammen, også en Claude du starter i et av skallene, som får sitt eget kort i lista. Skallene står under agenten når du er i den. Alle terminalene i sesjonen står på skjermen, hver i sitt kort, og et klikk på en rad gir den tastene. Radene som vises, er markert, og den som har tastene, sterkest. Et klikk i et kort gir det tastene. Drar du i tittelen, følger kortet musa, og slipper du det ved kanten av et annet kort, havner det ved siden av, og i midten over eller under det. Er kortet alene, flytter tittelen vinduet, og det gjør også et drag øverst i vinduet. Et dobbeltklikk på en tittel eller øverst i vinduet gjør det macOS er satt til, som å zoome vinduet. Med to kolonner endres bredden ved å dra i mellomrommet mellom dem. Knappene øverst til høyre står alltid på kortet med tastene, og på de andre når musa er over dem: `+` lager en ny terminal ved siden av, pilene gir kortet hele vinduet, og `×` stopper terminalen, som Cmd+W, og på agenten også skallene. Knappen ved siden av lista, eller Cmd+Enter, viser bare kortet med tastene, eller alle igjen. Med bare ett vist gir et klikk på en annen rad den plassen.

Hver sesjon har sitt eget oppsett. Går du til en annen agent, husker den første hvor kortene sto, og de står der når du kommer tilbake.

Bredden på lista endres ved å dra i kanten. Krysset på en rad stopper terminalen, og på agenten også skallene under den.

`nerdr diff`, `nerdr diff <mappe>` eller `nerdr diff <lenke til en PR>` i en terminal viser
diffen der, med kommentarene til Claude-en i terminalen. En PR hentes i en lokal klone: repoet
du står i, eller et i `NERDR_MAPPER`.

Innstillingene lagres i `~/.config/nerdr/innstillinger`, eller under `$XDG_CONFIG_HOME`,
som linjer med `navn=verdi`. Slettes fila, er alt som standard. Skriften og størrelsen
derfra, eller fra `NERDR_FONT` og `NERDR_FONT_SIZE`, som går foran, overstyrer
JetBrains Mono NL 13. Den er bygget inn i
appen fra `app/fonts/`, med lisensen (OFL) i `OFL.txt`, som `pakk-app.sh` legger i
bundelen.

## Filene

- `topbar.rs`: linja over lista, med knappene for lista, ny sesjon og
  grupperingen av kortene, og tittelen øverst i rammen rundt terminalen.
- `agents.rs`: lista til venstre.
- `front.rs`: siden i kortet når ingen terminal er åpen, med Cmd+N og Cmd+E.
- `diff.rs`: jetdiff i stedet for terminalen, i fargene til appen. jetdiff hentes fra branchen
  `nerdr-gpui-03` i forken `nicolayro/jetdiff`.
- `core.rs`: koblingen til kjernen, med en tråd som sender meldingene videre til GPUI.
  Lista, tilstandene og søket kommer fra `nerdr-client` (`Roster`, `list`, `search`).
- `shell_env.rs`: miljøet fra login-skallet.
- `terminal.rs`: `TerminalView`, som holder panene, lista og tilkoblingen. Resten av
  metodene ligger i `terminal/`:
  - `pane.rs`: én terminal på skjermen, med skjermen og cachen sin.
  - `paint.rs`: fontmålene og det som skal tegnes, rad for rad med cache.
  - `input.rs`: taster, utklipp og mus på vei til kjernen.
  - `messages.rs`: meldingene fra kjernen og listen de oppdaterer.
  - `render.rs`: visningen, også uten terminal.
- `element.rs`: tegningen (bakgrunner, rammetegn, tekst, markør) og IME.
- `grid.rs`: deler en rad i biter som formes hver for seg på riktig kolonne.
- `glyphs.rs`: rammetegn og blokktegn som linjer, buer og rektangler.
- `popup.rs`: det popupene har felles: bakgrunnen, panelet, feltet og linja nederst med tastene.
- `shortcuts.rs`: tastene til nerdr, i én tabell for macOS og én for Linux. Hjelpen og
  etikettene i vinduet leses derfra.
- `help.rs`: tastatursnarveiene (Cmd+?), som må følge tabellen over.
- `settings.rs`: innstillinger (Cmd+,) og fila de lagres i.
- `task.rs`: popupen for en ny chat med oppgaven skrevet først (Cmd+Shift+N).
- `picker.rs`: popupen for ny Claude i en mappe. Søket er `nerdr_client::search`, det
  samme som i TUI-en og kommandoene.
- `search.rs`: finn en sesjon (Cmd+E) og søk i samtaler (Cmd+R), i samme popup. Samtalene
  kommer fra `nerdr_client::history`, som leser dem i en tråd.
- `text_field.rs`: feltet popupene skriver i, med markøren og tastene for ord og linje.
- `links.rs`: lenkene på skjermen, både OSC 8 og URL-er i teksten.
- `menu.rs`: menyen et høyreklikk i terminalen åpner.
- `keys.rs`: fra GPUI-tastetrykk til `terminal.input`.
- `theme.rs`: fargene og oppslag av SGR-stiler.
