# nerdr-app

GUI-klienten til nerdr-core, skrevet med GPUI. Til venstre er terminalene i kjernen,
og klikker du én, vises den til høyre og får tastene.

```
scripts/app.sh          # nytt skall i mappa du står i
scripts/app.sh t3       # koble til en terminal som finnes
```

Scriptet bygger kjernen og appen og bruker en egen kjerne (`NERDR_CORE_SESSION=gui`),
så du ikke treffer Claude-ene dine. Åpne den samme terminalen i TUI-en med
`NERDR_CORE_SESSION=gui`. Lukker du vinduet, kjører terminalen videre i kjernen.

Appen er ikke med i `default-members`, så `cargo test` bygger ikke GPUI. Bruk
`cargo test -p nerdr-app` og `cargo clippy -p nerdr-app --all-targets`.

`NERDR_FONT` og `NERDR_FONT_SIZE` overstyrer JetBrains Mono NL 13.

## Filene

- `agents.rs`: lista til venstre.
- `core.rs`: koblingen til kjernen, med en tråd som sender meldingene videre til GPUI.
- `terminal.rs`: `TerminalView`, som holder skjermen, sender input og bygger det som
  skal tegnes, rad for rad med cache.
- `element.rs`: tegningen (bakgrunner, rammetegn, tekst, markør) og IME.
- `grid.rs`: deler en rad i biter som formes hver for seg på riktig kolonne.
- `glyphs.rs`: rammetegn og blokktegn som linjer, buer og rektangler.
- `keys.rs`: fra GPUI-tastetrykk til `terminal.input`.
- `theme.rs`: fargene og oppslag av SGR-stiler.
