# Installere nerdr

Skrevet for at Claude skal kunne installere og sette opp nerdr for brukeren.
Gå gjennom stegene i rekkefølge, og spør brukeren der det står.

## 1. Sjekk forutsetningene

nerdr trenger `nerdr-core`, som kjører terminalene. Ingen av dem har releaser
ennå, så begge bygges fra kildekoden. Rust 1.85 eller nyere må finnes
(`cargo --version`), og `nerdr-core` trenger i tillegg Zig, se `CLAUDE.md` i
repoet til `nerdr-core`. Mangler noe av dette, si det til brukeren og spør før du
installerer det.

## 2. Bygg og legg dem i PATH

`nerdr` har protokollen til `nerdr-core` som sti-avhengighet, så repoene må ligge
ved siden av hverandre, `nerdr-core-v1` og `nerdr`:

```
cargo build --release --manifest-path <mappe>/nerdr-core-v1/Cargo.toml
cargo build --release --manifest-path <mappe>/nerdr/Cargo.toml
```

Legg `nerdr` og `nerdr-core` fra `target/release` i samme mappe i `PATH`, som
`~/.local/bin`. nerdr finner kjernen i `NERDR_CORE`, ellers ved siden av seg
selv, ellers i `PATH`. Sier skallet at mappa ikke står i `PATH`, spør om du kan
legge til linja i skallets oppstartsfil (`~/.zshrc` for zsh). Kjør
`nerdr --version` for å se at det virker.

`scripts/installer.sh` laster ned en release og legger bare `nerdr` fra den.
Bruk den ikke før `nerdr-core` har releaser.

## 3. Mappene for nye Claude-sesjoner

«+ ny sesjon» øverst i agentlista i nerdr starter en Claude i en mappe brukeren
velger. Velgeren søker i mappene brukeren har brukt Claude i, og i mappene
under `~`, så det trengs ikke noe oppsett. Vil brukeren bare søke noen steder,
sett `NERDR_MAPPER` i skallets oppstartsfil, kolonseparert:

```
export NERDR_MAPPER=~/git:~/kode
```

## 4. Skillen

`skill/nerdr/SKILL.md` lærer en Claude å lese og styre de andre Claude-ene i
nerdr. Spør brukeren om du skal kopiere mappa `skill/nerdr` til
`~/.claude/skills/nerdr`.

## 5. Fortell brukeren hvordan nerdr brukes

- nerdr kjøres i en vanlig terminalfane. Er ingen kjerne i gang, starter nerdr en.
- Tastene går til terminalen brukeren er inne i. nerdr styres med knappene
  øverst i agentlista, eller med prefikset (`C-b` hvis ikke noe annet er satt i
  `NERDR_PREFIKS`) og en tast.
- Bare Claude som er startet i nerdr, vises. Startes Claude i en vanlig fane, ser
  ikke nerdr den. «+ ny sesjon», eller prefikset og `f`, starter en Claude,
  og prefikset og `r` fortsetter en tidligere samtale.
- Prefikset og `w` tar brukeren ut av en terminal til agentlista. `esc` går til
  programmet i terminalen.
- «? hjelp» øverst i agentlista, eller prefikset og `?`, viser tastene.
  `nerdr --help` viser det samme i terminalen.
- nerdr avsluttes med `C-c` fra agentlista, med prefikset og `d`, eller med
  «lukk nerdr» til høyre over panen. Claude-ene kjører videre i kjernen.
- Spør brukeren senere hvordan noe gjøres i nerdr, kjør `nerdr forklar`. Den
  sier hvordan det gjøres med knappene og med tastene.
- Du kan selv bruke `nerdr liste`, `nerdr samtaler` og `nerdr ny` med
  `--json`, for eksempel for å svare på hvilke Claude-er som venter på
  brukeren, eller for å fortsette en samtale.

## Hjelpe brukeren med oppsettet senere

`nerdr-core` kjører terminalene og Claude-ene, og nerdr viser dem. nerdr lagrer
valgene i `~/.local/share/nerdr/innstillinger` (eller under `$XDG_DATA_HOME`),
og resten er miljøvariabler i skallets oppstartsfil. `nerdr --help` viser
tastene og hvilket prefiks og hvilke mapper som gjelder.

| Brukeren vil | Svar |
| --- | --- |
| stoppe en Claude | `nerdr-core stop <id>`, med `terminal` fra `nerdr liste --json`. Spør først. |
| stoppe alt | Stopp hver terminal i `nerdr-core ls` med `nerdr-core stop <id>`. Spør først, for det stopper alle Claude-er og terminaler. |
| se en Claude som mangler i agentlista | Den kjører ikke i nerdr. Avslutt den, og fortsett samtalen med prefikset og `r` i nerdr. |
| ha en mappe i velgeren | Mapper under `~` er med, utenom skjulte mapper og det som er bygget. Står `NERDR_MAPPER` satt, sett mappa over den der. Eller start en Claude der med `nerdr ny <mappe>` og skriv noe til den, så står mappa i velgeren etter det. |
| et annet prefiks | `NERDR_PREFIKS=C-a` i skallets oppstartsfil. nerdr leser ikke `~/.tmux.conf`. |
| endre utseendet | Prefikset og `u`. |
| tilbake til standardutseendet | Slett `~/.local/share/nerdr/innstillinger`. |
| bruke en annen kjerne, som til prøving | `NERDR_CORE_SESSION=<navn>` foran `nerdr`. Samme verdi trengs for `nerdr-core`. |

## Oppdatere og fjerne

Bygg på nytt for å oppdatere. nerdr oppdaterer seg ikke selv. Fjern `nerdr` og
`nerdr-core` fra mappa de ligger i, og eventuelt `~/.local/share/nerdr`. Terminalene
i kjernen kjører til de stoppes, så stopp dem først hvis brukeren vil det.

Fjern også `NERDR_MAPPER`- og `PATH`-linjene du la til, hvis brukeren vil det.
