# nerdr-app

GUI-klienten til nerdr-core, skrevet med GPUI. Til venstre er terminalene i kjernen,
og klikker du én, vises den til høyre og får tastene.

```
scripts/app.sh          # nytt skall i mappa du står i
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

Appen er ikke med i `default-members`, så `cargo test` bygger ikke GPUI. Bruk
`cargo test -p nerdr-app` og `cargo clippy -p nerdr-app --all-targets`.

## Taster

Midlertidige, til prefikstastene fra TUI-en kommer.

| Tast | |
|---|---|
| Cmd+N | ny Claude i en mappe |
| Cmd+K | ny chat med oppgaven du skriver, der Claude finner mappene selv |
| Cmd+R | fortsett en tidligere samtale |
| Cmd+T | mellom agenten og skallet i sesjonen, som lages første gang |
| Cmd+D | diffen til mappa, eller det `nerdr diff` sist ba om, fra jetdiff, eller tilbake til terminalen |
| c eller dobbeltklikk | i diffen: kommentar på linja, som Claude-en får når du trykker Enter |
| Cmd+↓ eller F4 | i diffen: Neovim på linja, i samme sesjon. Når du går ut, er du tilbake i diffen |
| Cmd+B | skjul eller vis lista |
| Cmd+G | flatt eller lilla og turkis bak vinduet |
| Cmd+↑ / Cmd+↓ | kortet over eller under |
| Cmd+1–9 | kort nummer 1–9 |
| Cmd+plus / Cmd+minus / Cmd+0 | større, mindre eller vanlig skrift |
| Cmd+klikk | åpner lenken under musa, som er understreket når Cmd holdes |

Bredden på lista endres ved å dra i kanten. Krysset på kortet stopper terminalen.

`nerdr diff`, `nerdr diff <mappe>` eller `nerdr diff <lenke til en PR>` i en terminal viser
diffen der, med kommentarene til Claude-en i terminalen. En PR hentes i en lokal klone: repoet
du står i, eller et i `NERDR_MAPPER`.

`NERDR_FONT` og `NERDR_FONT_SIZE` overstyrer JetBrains Mono NL 13. Den er bygget inn i
appen fra `app/fonts/`, med lisensen (OFL) i `OFL.txt`, som `pakk-app.sh` legger i
bundelen.

## Filene

- `topbar.rs`: linja over lista, med knappene for lista, ny sesjon og
  grupperingen av kortene, og tittelen øverst i rammen rundt terminalen.
- `agents.rs`: lista til venstre.
- `diff.rs`: jetdiff i stedet for terminalen, i fargene til appen. Eksperiment: jetdiff hentes
  fra en lokal klone på branchen `nerdr` i `~/git/jetdiff`, med Rust 1.99.
- `core.rs`: koblingen til kjernen, med en tråd som sender meldingene videre til GPUI.
- `shell_env.rs`: miljøet fra login-skallet.
- `terminal.rs`: `TerminalView`, som holder skjermen, lista og tilkoblingen. Resten av
  metodene ligger i `terminal/`:
  - `paint.rs`: fontmålene og det som skal tegnes, rad for rad med cache.
  - `input.rs`: taster, utklipp og mus på vei til kjernen.
  - `messages.rs`: meldingene fra kjernen og listen de oppdaterer.
  - `render.rs`: visningen, også uten terminal.
- `element.rs`: tegningen (bakgrunner, rammetegn, tekst, markør) og IME.
- `grid.rs`: deler en rad i biter som formes hver for seg på riktig kolonne.
- `glyphs.rs`: rammetegn og blokktegn som linjer, buer og rektangler.
- `popup.rs`: det popupene har felles: bakgrunnen, panelet, feltet og linja nederst med tastene.
- `task.rs`: popupen for en ny chat med oppgaven skrevet først (Cmd+K).
- `picker.rs`: popupen for ny Claude og tidligere samtaler. Søket er `kjerne::ny`, det
  samme som i TUI-en.
- `links.rs`: lenkene på skjermen, både OSC 8 og URL-er i teksten.
- `keys.rs`: fra GPUI-tastetrykk til `terminal.input`.
- `theme.rs`: fargene og oppslag av SGR-stiler.
