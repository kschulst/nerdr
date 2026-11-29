# Installere nerdr

Skrevet for at Claude skal kunne installere og sette opp nerdr for brukeren.
Gå gjennom stegene i rekkefølge, og spør brukeren der det står.

## 1. Sjekk forutsetningene

nerdr trenger `nerdr-core`, som kjører terminalene. Begge ligger i samme
release for macOS (arm64 og x86_64). På andre maskiner bygges
de fra kildekoden med Rust 1.85 eller nyere og Zig, se «Bygge fra kildekoden» i
README. Mangler noe av dette, si det til brukeren og spør før du installerer det.

## 2. Installer dem

```
curl -fsSL https://github.com/nicolayro/nerdr/releases/latest/download/installer.sh | sh
```

Scriptet legger `nerdr` og `nerdr-core` i samme mappe. Sier det at mappa ikke
står i `PATH`, spør om du kan legge til linja i skallets oppstartsfil
(`~/.zshrc` for zsh). Kjør `nerdr --version` for å se at det virker.

Har brukeren brukt en versjon av nerdr med tmux, står tmux-sesjonene igjen. Si
at nerdr ikke ser dem, og at samtalene fortsettes i nerdr med prefikset og `r`.
Har brukeren et annet prefiks enn `C-b` i `~/.tmux.conf`, spør om du skal sette
`NERDR_PREFIKS` til det i skallets oppstartsfil.

## 3. Mappene for nye Claude-sesjoner

«+ ny sesjon» øverst i agentlista i nerdr starter en Claude i en mappe brukeren
velger. Velgeren søker i mappene brukeren har brukt Claude i, og i mappene
under `~`, så det trengs ikke noe oppsett. Vil brukeren bare søke noen steder,
sett `NERDR_MAPPER` i skallets oppstartsfil, kolonseparert:

```
export NERDR_MAPPER=~/git:~/kode
```

## 4. Skillen

`installer.sh` har lagt skillen i `~/.claude/skills/nerdr`. Den lærer en Claude å
lese og styre de andre Claude-ene i nerdr. Sier utskriften at en eldre skill er
flyttet til `~/.claude/sikkerhetskopi/`, si fra til brukeren hvor den ligger.
Den gamle skillen brukte tmux og virker ikke med nerdr 0.14.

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

Kjør `installer.sh` på nytt for å oppdatere. nerdr oppdaterer seg ikke selv.
`avinstaller.sh` fjerner `nerdr`, `nerdr-core` og skillen den la, og
`~/.local/share/nerdr` kan slettes. Terminalene i kjernen kjører til de stoppes,
så stopp dem først hvis brukeren vil det.

Fjern også `NERDR_MAPPER`- og `PATH`-linjene du la til, hvis brukeren vil det.
