# nerdr

nerdr er appen, TUI-et og kommandoene for Claude-sesjoner. nerdr kjører ikke Claude selv.
nerdr-core i `core/` eier terminalene og holder dem i live,
og nerdr kobler seg til som en klient over en Unix-socket med JSON-RPC.
tmux brukes bare som vert for nerdr i `scripts/tui-test.sh`.

## Oppbygning

- `core/` er nerdr-core. Den er på engelsk og har sin egen `CLAUDE.md` og
  `docs/design.md`. Første bygg trenger Zig og `core/scripts/fetch-ghostty.sh`.
- `client/` er nerdr-client, på engelsk. Den vet ikke hvordan noe vises: tilkoblingen
  til nerdr-core (`link`), terminalene (`terminal`, `roster`), Claude-ene og hva som
  venter på deg (`agent`), rekkefølgen i lista (`list`), hva som ryddes bort
  (`cleanup`), tidligere samtaler og registeret (`claude_code`), søket i velgeren
  (`search`), det som ble skrevet i samtalene (`history`), repoet og branchen (`repo`), å starte en Claude (`launch`) og å åpne
  igjen det forrige kjernen kjørte (`restore`).
  Kommandoene, TUI-et og appen bruker den.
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

I klienten heter de på engelsk det som står i parentes.

- **Kjerne** (`link::Core`) er én nerdr-core, med id-en fra `NERDR_CORE_SESSION` og
  socketen sin. Det er ikke en sesjon: sesjonene er grupperinger av terminaler inni kjernen.
- **Terminal** er det kjernen kjører (`Terminal`, `TerminalId`, `t3`). **Sesjon** er
  kjernen sin (`SessionId`, `Terminal.session`, `s2`), med et navn som kan endres, og
  **fane** (`Tab`) er én terminal i den. nerdr grupperer på id-en og viser navnet. Det
  finnes ingen splitter.
- **Claude** er en Claude Code som kjører i en terminal (`agent::Claude`), og
  **samtale** (`Conversation`, `ConversationId`) er den Claude Code kaller `sessionId`.
- **Tilstand** (`ClaudeState`) er det Claude melder selv: spør, jobber eller klar.
- **Agent** (`Agent`) er et kort i agentlista: en Claude, en nerdr nettopp har startet,
  eller et program som står igjen i en sesjon der Claude-en er borte.
- **Merke** (`Badge`) er det kortet viser, og **gruppe** (`Group`) gir fargen og står
  i JSON. Det som venter på deg, er en Claude som spør, eller som er ferdig med noe
  du ikke har sett. Lista er delt i **aktive** og **ledige** (`Activity`), og
  `Section` er delene lista vises i. Claude-er startet av en Claude er et **kull**
  (`Batch`), og `Pins` holder på plassene kortet og kullet du er i hadde.

## Før commit

```
cargo test && cargo clippy --all-targets && cargo build
scripts/tui-test.sh          # når tui/, cli/, client/, core/ eller scriptet er endret
scripts/installer-test.sh    # når installer.sh eller avinstaller.sh er endret
cargo test -p nerdr-app && cargo clippy -p nerdr-app --all-targets -- -D warnings
                             # når app/ eller det appen bruker i client/ er endret
```

`tui-test.sh` skriver bare ut sjekkene som feiler, med skjermen til nerdr. Den
trenger tmux som vert, og kjører mot en isolert kjerne. Er `NERDR_CORE` ikke
satt, bygges kjernen i `target/kjerne`. Alt som starter en kjerne i en test,
bruker `NERDR_CORE_SESSION` og en kort temp-mappe, aldri `default`.

## Release

`scripts/release.sh patch|minor` fra main. Kratene under `core/` har sin egen
versjon, som scriptet bare øker når koden i `core/` er endret, ikke testene og
dokumentasjonen, og som avgjør om nerdr ber om `nerdr oppgrader`.

## Konvensjoner

- Norsk i `cli/` og `tui/`: navn, kommentarer og tekst i TUI-en, med æ, ø og
  å. `core/` og `client/` er på engelsk. I `app/` er navn og kommentarer på engelsk, men
  teksten i vinduet er norsk. Commit-meldinger er norske overalt.
- Kommentarer forklarer hvorfor, ikke hva.
- Få avhengigheter og ingen automatisk oppdatering. Det eneste nettverkskallet er
  `release.rs` i appen. Det gjøres én gang i timen når brukeren har sagt ja, og når
  brukeren trykker på en knapp under Oppdateringer i innstillingene.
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
