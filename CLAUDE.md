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
  (`register`), hva som venter på deg (`merke`), tidligere samtaler
  (`samtaler`), repoet og branchen (`git`) og å starte en Claude (`start`).
- `tui/` er binæren. `main.rs` har argumentene, hendelsene og svartypene,
  `app.rs` `App` med hendelsesløkka, og `app/` resten av metodene på `App`
  etter hva som utløser dem: `hendelser.rs` svarene og varslene fra kjernen,
  `vindu.rs` terminalen som vises og fanene, `tast.rs` tastene og kopimodus,
  `mus.rs` musen, `liste.rs` rekkefølgen i lista og `handling.rs` handlingene
  og nye Claude-er. `agent.rs` er hva et kort i agentlista er, `kommandoer.rs` `liste`, `samtaler` og
  `ny`, `ny.rs` mappevelgeren, `handlinger.rs` handlingene bak `:`,
  `utseende.rs` valgene i innstillingene, `innstillinger.rs` fila de og
  bredden på lista lagres i, og `palett.rs` fargene til terminalen, som
  markeringen og tonene blandes av. `taster.rs` er prefikset og tastene og
  musen som hendelser til kjernen, `historikk.rs` radene over skjermen fra
  `terminal.scrollback`, `markering.rs` og `kopimodus.rs` det som kopieres,
  `rydd.rs` sesjoner med bare skall igjen, `bokser.rs` hvor panen tegnes og
  `omverden.rs` det `App` gjør utenfor seg selv, med en falsk i testene.
- `tegn.rs` er tegningen, delt etter flate: `tegn/liste.rs` agentlista,
  `tegn/kort.rs` kortene og overskriftene, `tegn/faner.rs` fanene,
  `tegn/knapper.rs` knappene og hintet, `tegn/pane.rs` panene og rammene,
  `tegn/popup.rs` popupene og søkemenyene, `tegn/stil.rs` fargene og stilene,
  og `tegn/treff.rs` hva musen står over (`Mål`).

## Begreper

- **Terminal** er det kjernen kjører (`t3`). **Sesjon** er terminalene med
  samme etikett `nerdr.sesjon`, og **fane** er én terminal i den. Det finnes
  ingen splitter. Ordene vindu og pane er tmux sine, og står bare der tmux er
  vert for nerdr.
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

## Konvensjoner

- Norsk overalt: navn, kommentarer, tekst i appen og commit-meldinger, med æ, ø
  og å.
- Kommentarer forklarer hvorfor, ikke hva.
- Få avhengigheter, ingen nettverkskall og ingen automatisk oppdatering.
- JSON fra kommandoene har `versjon`. Felt legges til, men endres ikke.

## Formatene til Claude Code

Ingen av dem er dokumentert. Felt som mangler eller har ukjente verdier, gir
ingen tilstand, aldri en feil.

- `~/.claude/sessions/<pid>.json`, eller under `$CLAUDE_CONFIG_DIR`: `status` (`waiting`, `busy`, `idle`),
  `statusUpdatedAt`, `cwd` og `sessionId`.
- `~/.claude/projects/<mappe>/<id>.jsonl`: `custom-title`, `ai-title`,
  `last-prompt` og `cwd` skrives på nytt nær slutten etter hver tur, så bare de
  siste 256 KB leses.
- Panetittelen er oppgaven, etter tegnet foran (`✳ Fiks testene`).
