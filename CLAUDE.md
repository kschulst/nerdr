# nerdr

TUI og kommandoer for Claude-sesjoner. nerdr kjører ikke Claude selv.
nerdr-core i `core/` eier terminalene og holder dem i live,
og nerdr kobler seg til som en klient over en Unix-socket med JSON-RPC.
tmux brukes bare som vert for nerdr i `scripts/tui-test.sh`.

## Oppbygning

- `core/` er nerdr-core. Den er på engelsk og har sin egen `CLAUDE.md` og
  `docs/design.md`. Første bygg trenger Zig og `core/scripts/fetch-ghostty.sh`.
- `kjerne/` vet ikke hvordan noe vises: tilkoblingen til nerdr-core
  (`kobling`), terminalene slik nerdr ser dem (`terminaler`), registeret
  (`register`), hvilke terminaler som får kort (`agent`), hva som venter på
  deg (`merke`), hva som ryddes bort (`rydd`), tidligere samtaler
  (`samtaler`), repoet og branchen (`git`), velgeren for ny sesjon (`ny`),
  å starte en Claude (`start`), rekkefølgen i lista (`grupper`) og prefikset i
  TUI-et (`prefiks`). Kommandoene, TUI-et og appen bruker den.
- `cli/` er binæren `nerdr`, med kommandoene Claude-ene og skillen bruker.
  Uten argumenter åpner den appen, og `nerdr --tui` starter `nerdr-tui`.
  Kommandoene og teksten deres er en kontrakt, så de har sitt eget krat.
- `tui/` er `nerdr-tui`, TUI-et, som bare vedlikeholdes. `main.rs` har
  hendelsene og svartypene, `app.rs` `App` med hendelsesløkka, og `app/`
  resten av metodene på `App` etter hva som utløser dem. `tegn.rs` er
  tegningen, delt etter flate i `tegn/`. Resten er én fil per tema, og `//!`
  øverst sier hva den har.
- `app/` er nerdr-app, GUI-klienten i GPUI. Teksten i vinduet er norsk, og
  `app/README.md` sier hvordan den bygges og testes.

## Begreper

- **Terminal** er det kjernen kjører (`t3`). **Sesjon** er kjernen sin
  (`Terminal.session`, `s2`), med et navn som kan endres, og **fane** er én
  terminal i den. nerdr grupperer på id-en og viser navnet. Det finnes ingen
  splitter.
- **Claude** er en Claude Code som kjører i en terminal (`register::Claude`), og
  **samtale** er den Claude Code kaller `sessionId`.
- **Tilstand** er det Claude melder selv: spør, jobber eller klar.
- **Agent** er et kort i agentlista: en Claude, en nerdr nettopp har startet,
  eller et program som står igjen i en sesjon der Claude-en er borte.
- **Merke** er det kortet viser, og **gruppe** gir fargen og står i JSON.
  Det som venter på deg, er en Claude som spør, eller som er ferdig med noe
  du ikke har sett. Lista er delt i **aktive** og **ledige** (`grupper::Del`).

## Før commit

```
cargo test && cargo clippy --all-targets && cargo build && scripts/tui-test.sh
scripts/installer-test.sh    # når installer.sh eller avinstaller.sh er endret
```

`tui-test.sh` skriver bare ut sjekkene som feiler, med skjermen til nerdr. Den
trenger tmux som vert, og kjører mot en isolert kjerne. Er `NERDR_CORE` ikke
satt, bygges kjernen i `target/kjerne`. Alt som starter en kjerne i en test,
bruker `NERDR_CORE_SESSION` og en kort temp-mappe, aldri `default`.

## Release

`scripts/release.sh patch|minor` fra main. Kratene under `core/` har sin egen
versjon, som scriptet bare øker når `core/` er endret, og som avgjør om nerdr ber
om `nerdr oppgrader`.

## Konvensjoner

- Norsk i `kjerne/`, `cli/` og `tui/`: navn, kommentarer og tekst i TUI-en, med æ, ø og
  å. `core/` er på engelsk. I `app/` er navn og kommentarer på engelsk, men
  teksten i vinduet er norsk. Commit-meldinger er norske overalt.
- Kommentarer forklarer hvorfor, ikke hva.
- Få avhengigheter og ingen automatisk oppdatering. Det eneste nettverkskallet er
  `kjerne::oppdatering`, som appen gjør én gang i timen når brukeren har sagt ja.
- JSON fra kommandoene har `versjon`. Felt legges til, men endres ikke.

## Formatene til Claude Code

Ingen av dem er dokumentert. Felt som mangler eller har ukjente verdier, gir
ingen tilstand, aldri en feil.

- `~/.claude/sessions/<pid>.json`, eller under `$CLAUDE_CONFIG_DIR`: `updatedAt`,
  `statusUpdatedAt`, `sessionId` og `kind` (`interactive` er de som teller).
- `~/.claude/projects/<mappe>/<id>.jsonl`: `custom-title`, `ai-title`,
  `last-prompt` og `cwd` skrives på nytt nær slutten etter hver tur, så bare de
  siste 256 KB leses.
- Tittelen er oppgaven, etter tegnet foran (`✳ Fiks testene`).
