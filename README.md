# nerdr

nerdr gir deg oversikt over Claude Code-sesjonene dine. Du ser hvilke
Claude-er som spør om noe og hvilke som er ferdige, og går inn i den du vil.
nerdr er et TUI mot `nerdr-core`, som kjører terminalene og holder dem i live
mens nerdr er lukket. Den gjør ingen nettverkskall og oppdaterer seg ikke
selv. Den virker bare med Claude Code, på macOS. Linux er ikke prøvd.

![nerdr](docs/nerdr.png)

## Forutsetninger

- [Claude Code](https://claude.com/claude-code)
- `nerdr-core`, som nerdr starter selv når den trengs
- macOS

## Installere

```
curl -fsSL https://github.com/nicolayro/nerdr/releases/latest/download/installer.sh | sh
```

- `nerdr` og `nerdr-core` legges i `~/opt/bin`, `~/bin` eller `~/.local/bin`,
  den første som finnes, eller der nerdr ligger fra før.
- `NERDR_BIN=<mappe>` foran `sh` velger en annen mappe, og
  `NERDR_VERSJON=v0.1.0` en bestemt versjon.
- Kjør kommandoen på nytt for å oppdatere. nerdr oppdaterer seg ikke selv.
- Kommer du fra en versjon med tmux, står de gamle tmux-sesjonene igjen. nerdr
  ser dem ikke lenger, så fortsett samtalene i nerdr med prefikset og `r`.

Du kan også be Claude om å sette opp nerdr etter [INSTALL.md](INSTALL.md).

## Kom i gang

1. Installer nerdr som over.
2. Kjør `nerdr` i en vanlig terminalfane.
3. Start en Claude med prefikset og `f`, eller «+ ny sesjon» øverst i agentlista,
   og velg en mappe. Du er inne i den nye Claude-en med en gang.
4. Prefikset og `w` tar deg tilbake til agentlista. Der blar du med piltastene og
   går inn i en Claude med `⏎`. Det som vises, byttes først da, og `esc` tar
   deg tilbake dit du var.
5. Prefikset og `?` viser hjelpen. Prefikset er `C-b`, se [Prefikset](#prefikset).

## Bruk

Kjør `nerdr` i en vanlig terminalfane. Bare Claude som er startet i nerdr eller
med `nerdr-core`, vises. Er ingen kjerne i gang, starter nerdr en.

### Agentlista

Tastene går til terminalen du er inne i, også `esc`. nerdr selv styrer du med
knappene, eller med prefikset og en tast. I agentlista er det bare disse:

| Tast | Hva |
| --- | --- |
| `↑` `↓` / `k` `j` | Velg Claude |
| `⏎` | Gå inn i Claude-en |
| `esc` | Tilbake til panen du var i |
| `C-c` | Avslutt |

Andre bokstaver i agentlista gjør ingenting.

Hver Claude står i en boks, med tegnet, repoet og tiden i toppkanten, oppgaven
inni og branchen under. Uten oppgave er navnet på sesjonen tittelen. Et worktree står med navnet til repoet det er laget fra. Agentlista er delt i to:

| | |
| --- | --- |
| **aktive** | `●` spør om noe, `✕` har stoppet på en feil, `◆` er ferdig og venter på deg, `◐` jobber, `◌` starter |
| **ledige** | `○` er ferdig, og du har gått ut av den uten å sette den i gang igjen |

Den du er inne i, er aldri ledig. Kortet til den som vises, har en svak
bakgrunn, og i agentlista har kortet du står på, sterk bakgrunn og fet tekst.
Blant de aktive står den som sist ble aktiv, øverst, og blant de ledige den som
sist ble ferdig. Det står hvor lenge den har ventet, jobbet eller vært ferdig.
Får ikke agentlista plass, ruller den med musehjulet og følger kortet du står på.
Pilene under streken øverst og nederst sier at det er flere over og under, og
pila øverst er oransje når noen over venter på deg. Et klikk på en pil ruller
en side.

Øverst i agentlista står versjonen og «? hjelp», og under dem «+ ny sesjon» og
sorteringen, med en strek under som er lik i alle sorteringene. «lukk nerdr»
står til høyre på raden med fanene. Etter prefikset står tastene du kan trykke,
nederst i agentlista. Claude-ene kjører videre i `nerdr-core` når nerdr
avslutter, og er der neste gang du starter nerdr. Vil du stoppe en av dem uten
nerdr, er det `nerdr-core stop <id>`, med id fra `nerdr liste --json`.

Prefikset og `:` viser handlingene: alt nerdr kan gjøre, med tasten ved siden av,
og du søker fram det du vil og trykker `⏎`. Valgene i innstillingene står der
også, som «minimal liste» og «bred agentliste».

Dra i streken mellom agentlista og panen for å gjøre agentlista bredere eller
smalere, eller velg bredden i innstillingene. Drar du den helt inn, blir
agentlista en stripe med bare tegnene, og et dobbeltklikk på streken eller
prefikset og `b` bytter mellom stripa og bredden du hadde. Bredden står i
innstillingsfila (se [Innstillinger](#innstillinger)), så den er den samme neste
gang.

Når du sist var inne i en Claude, husker nerdr det som en etikett på
terminalen i kjernen, så det en Claude blir ferdig med mens nerdr er lukket,
venter på deg neste gang.

### Musen

Et klikk på en Claude i agentlista går inn i den. Et klikk i panen går også inn, og
et klikk i agentlista utenfor kortene tar deg ut igjen. Står musen
over et kort, kommer `×` der tiden står. Den stopper alle terminalene i sesjonen
til Claude-en, med det du har åpnet ved siden av, etter at du har svart. Kjører noe annet enn et
skall der, står det i spørsmålet. Klikk og
musehjul i terminalen går videre når programmet der har slått på mus, som Claude
Code i fullskjerm. Ellers ruller hjulet i historikken til terminalen, helt opp
til det eldste kjernen har, og en tast tar deg tilbake til bunnen. Det du
drar over, kopieres når du slipper, med `pbcopy`, `wl-copy`, `xclip` eller
`xsel`. Prefikset og `[` gir kopimodus, med en markør
og tastene fra copy-mode-vi i tmux: `hjkl`, `w b e`, `0 ^ $`, `gg G`, `H M L` og
`C-u C-d`. `v` og `V` markerer, `o` bytter ende og `y` kopierer, og markeringen
kan være lengre enn skjermen. Sporer programmet musen, går drag og hjul til det,
og da kopierer du i kopimodus eller med Shift fra terminalen.
I handlingene, i popupen for ny sesjon og i innstillingene kjører eller
velger et klikk det du klikker på, hjulet blar, og et klikk utenfor lukker.

### Panen og fanene

Hver sesjon har én pane, med Claude-en i en fane og så mange skall du vil i
de andre. nerdr har ingen splitter. Prefikset og `c` starter `$SHELL -l` i
mappa til terminalen som vises, som en ny fane, og «+» etter fanene gjør det samme. Øverst står navnet på
sesjonen og fanene i den, sortert etter når de ble startet og med navnet til programmet som kjører i
forgrunnen, og «claude» for Claude-en. Foran navnet står merket til Claude-en,
eller nummeret på fanen. Fanen som vises, har bakgrunn, og den og fanen under
musen har `×`, som stopper fanen etter at du har svart. Et klikk på en fane
viser den, og et midtklikk stopper den. Fra agentlista går du alltid inn i
Claude-fanen.

Er det bare skall igjen i en sesjon nerdr har laget, stopper nerdr den etter ti sekunder.

Tastene går til programmet i panen, også `esc` og `C-c`. Prefikset og `w` tar
deg ut til agentlista, og prefikset to ganger sender prefikset til programmet.
Limer du inn noe som kan kjøre kommandoer, spør nerdr først.

### Prefikset

Prefikset er det du setter i `NERDR_PREFIKS`, ellers `C-b`. Tastene etter det
virker både fra agentlista og fra panen:

| Etter prefikset | Hva |
| --- | --- |
| `:` | Handlinger: alt nerdr kan gjøre, søkbart |
| `f` | Ny sesjon |
| `F` | Ny chat, uten prosjekt |
| `r` | Hent en tidligere samtale |
| `c` | Ny fane, i mappa til terminalen som vises |
| `n` `p` | Neste og forrige fane |
| `0`–`9` | Fanen med det nummeret |
| `l` | Siste fane, den du var i før |
| `&` | Stopp fanen |
| `[` | Kopimodus |
| `(` `)` | Forrige og neste sesjon |
| `$` | Nytt navn på sesjonen |
| `b` | Agentlista som stripe, og tilbake |
| `u` | Innstillinger |
| `w` `s` | Tilbake til agentlista |
| `d` | Avslutt |
| `?` | Hjelp |
| prefikset | Send prefikset til programmet |

nerdr leser ikke `.tmux.conf`, og tastene kan ikke bindes om.

### Starte og fortsette

«+ ny sesjon» øverst i agentlista, eller prefikset og `f`, åpner en popup der du
søker fram en mappe, og `⏎` starter `claude`
der i en ny sesjon med samme navn som mappa. Finnes sesjonen, får den nye
et nummer etter navnet, som `nerdr-2`, så fanene du lager ved siden av en
Claude, hører til den. Prefikset og `$` gir sesjonen du er i, eller kortet du
står på i agentlista, et annet navn. Har en annen sesjon navnet, sier nerdr fra,
og du kan skrive et annet. Claude og skallene i fanene starter med miljøet nerdr
har, ikke det `nerdr-core` hadde da den startet, så en `PATH` du har endret
siden, er med. Lista er tom til du skriver. Velgeren søker i mappene
du har brukt Claude i, og i alle mappene under `NERDR_MAPPER`, som er `~` om
du ikke har satt den. Ved like gode treff står mappene du har brukt, først. I
et git-repo er bare repoet og prosjektene i det med, inntil fire nivåer ned,
som appene i et monorepo. Et prosjekt er en mappe med
`package.json`, `pom.xml`, `build.gradle`, `Cargo.toml`, `go.mod`,
`pyproject.toml` eller `deno.json`. Skjulte mapper, `node_modules`, `target`,
`build`, testmapper og `~/Library` er ikke med. Mappene leses på nytt hver gang
velgeren åpnes, så en mappe du nettopp har laget, er med. Til alle er lest,
står det `…` etter antallet.

Avslutter Claude-en i en sesjon, lukkes sesjonen etter ti
sekunder når det bare står skall igjen i den. Kjører noe annet der, som `nvim`,
står sesjonen i agentlista som «uten Claude» med programmene, til du lukker den med
`×`.

Prefikset og `r`, eller «hent samtale» i handlingene, viser de siste samtalene dine med mappe, tittel og alder, og `⏎`
fortsetter den du velger, i mappa den hørte til. Samtaler som kjører, står ikke
der. `C-r` i popupen bytter mellom samtalene og mappene.

Prefikset og `F` starter en Claude uten prosjekt, for et raskt spørsmål, uten
velgeren. Den starter i `~/.local/share/nerdr/chat`, eller i
`$XDG_DATA_HOME/nerdr/chat` når den er satt. Sesjonene heter `chat`, `chat-2`
og så videre, og samtalene kan hentes igjen med prefikset og `r`.

I alle tilfellene er du inne i den nye Claude-en med en gang.

## Kommandoer

For script og agenter, ved siden av TUI-et. Med `--json` kommer svaret som JSON
med et `versjon`-felt.

| | |
| --- | --- |
| `nerdr liste` | Claude-ene i kjernen, gruppert som i TUI-et, med terminal, mappe, repo, branch og oppgave |
| `nerdr samtaler` | Tidligere samtaler, nyest først, med id, mappe og tittel |
| `nerdr ny <mappe>` | Start en Claude i mappa, som «+ ny sesjon» |
| `nerdr ny --chat` | Start en Claude uten prosjekt, som prefikset og `F` |
| `nerdr ny --fortsett <id>` | Fortsett en samtale i mappa den hørte til, som «hent samtale» |
| `nerdr ny … --navn <navn> -- <prompt>` | Med et navn på sesjonen og i agentlista, og den første meldingen |
| `nerdr forklar` | Hvordan nerdr brukes, skrevet for en agent som skal forklare det eller gjøre noe for deg. `nerdr --help` viser til den. |

I JSON fra `liste` er `tilstand` det Claude melder selv (`venter`, `jobber`,
`klar` eller `feil`), eller `null` når nerdr ikke kjenner statusen. `merke` er det agentlista viser (`spør`, `feil`, `ulest`, `jobber`, `sett` eller
`starter`, for en Claude nerdr nettopp har startet og som ikke har meldt noen status), og `gruppe` er `venter`
for `spør`, `feil` og `ulest`, `jobber` for `jobber` og `starter`, og `ferdig` for `sett`.
`sett` er da du sist var inne i Claude-en i nerdr, i millisekunder som
`endret`, eller `null` når nerdr ikke har sett den. `terminal` er id-en i
kjernen, som `t3`, og den du gir til `nerdr-core read`, `send` og `wait`. `pane`
har samme verdi, for dem som leser det fra før. `sesjon` er navnet på sesjonen,
`sesjon_id` id-en i kjernen, som `s2`, som står fast når navnet endres, og
`vindu` nummeret på fanen. `ny` har også `sesjon` og `sesjon_id`.

Skillen i `skill/nerdr/SKILL.md` lærer en Claude å bruke disse kommandoene og
`nerdr-core` til å lese og styre de andre. `installer.sh` legger den i
`~/.claude/skills/nerdr`, eller under `$CLAUDE_CONFIG_DIR`. Ligger det en skill
der fra før som ikke er installert av nerdr, flyttes den til
`~/.claude/sikkerhetskopi/` først. `avinstaller.sh` fjerner bare en skill
installeren la der.

## Innstillinger

Prefikset og `u` åpner innstillingene. Et klikk på en verdi velger den, og
valget gjelder med en gang. Valgene og bredden på agentlista står i
`~/.local/share/nerdr/innstillinger`, eller under `$XDG_DATA_HOME`. Et valg som
bare gjelder for valget over, står rett under det, og er borte når det
ikke gjelder.

| | |
| --- | --- |
| **ramme** | `bokser` gir panen en boks med avrundede hjørner. `linjer` lar den fylle visningen, med en strek mot agentlista. `vindu` har agentlista og panen i hver sin ramme inntil hverandre. |
| **bredde** | Hvor bred agentlista er: `smal`, `vanlig` eller `bred`. Har du dratt i streken, står nivået som er nærmest. |
| **kortdesign** | `vanlig` har en boks for hver Claude. `minimal` har én linje for hver, med tegnet, oppgaven og tiden. |
| **oppgave** | Hvor mange linjer oppgaven får i boksen, fra `1` til `3`. Bare med `vanlig`. |
| **sortering** | `prioritert` deler agentlista i aktive og ledige. `prosjekt` har en gruppe for hvert repo, og både repoene og Claude-ene i dem står i den rekkefølgen de ble startet. `←` og `→`, eller `h` og `l`, bretter repoet sammen og ut. `aktivitet` har ingen grupper, og den som sist endret tilstand, står øverst. Et klikk på sorteringen øverst til høyre i agentlista bytter til neste. |
| **snarveier** | `på` gir knapper nederst i agentlista for ny sesjon, hent samtale, ny terminal, innstillinger og handlinger, med tasten etter prefikset som gjør det samme. Når agentlista er lav, er de borte. |

Standard er linjer ved siden av agentlista, vanlig bredde, vanlig kortdesign, én linje
til oppgaven, sortert prioritert og uten snarveier nederst. Fargen til
gruppen, mappa under branchen og navnet på repoet med strek på begge sider
over Claude-ene når lista er sortert etter prosjekt, har ingen innstilling. De
ledige står under de aktive. `nerdr liste` er alltid sortert prioritert.
I fila står linjene `liste=<bredde>[ stripe]` og
`utseende=<valgene som nøkkel=verdi>`. Linjer og verdier nerdr ikke kjenner,
hoppes over, og fila kan slettes.

## Miljøvariabler

| | |
| --- | --- |
| `NERDR_MAPPER` | Mappene mappevelgeren søker under, i tillegg til dem du har brukt Claude i. Kolonseparert, som `~/git:~/kode`. Standard er `~`. |
| `NERDR_PREFIKS` | Prefikset, skrevet som `C-a`, `M-a` eller `C-Space`. Standard er `C-b`. |
| `NERDR_CORE` | Stien til `nerdr-core`. Standard er den ved siden av `nerdr`, ellers den i `PATH`. |
| `NERDR_CORE_SESSION` | Navnet på kjernen, så du kan ha flere, som en til prøving. Standard er `default`. |
| `CLAUDE_CONFIG_DIR` | Katalogen til Claude Code, som for Claude Code selv. Standard er `~/.claude`. |

## Avinstallere

```
curl -fsSL https://github.com/nicolayro/nerdr/releases/latest/download/avinstaller.sh | sh
```

Det fjerner `nerdr` og `nerdr-core` fra mappene over. Terminalene i kjernen
kjører til du stopper dem, og kjernen med dem.
nerdr lagrer ingenting annet enn innstillingene og mappa for chat,
`~/.local/share/nerdr`, som du kan slette. Har du satt `NERDR_MAPPER`, kan linja
fjernes fra skallets oppstartsfil.

## Bygge fra kildekoden

Krever Rust 1.85 eller nyere, og Zig for å bygge Ghostty til `nerdr-core`
(versjonen står i `core/CLAUDE.md`).

```
core/scripts/fetch-ghostty.sh
cargo build --release
```

Legg `nerdr` og `nerdr-core` fra `target/release` i samme mappe i `PATH`, eller
sett `NERDR_CORE`.

## Utvikle

- `cargo run` starter nerdr. Testene og `scripts/tui-test.sh` bygger kjernen i
  `target/kjerne` når `NERDR_CORE` ikke er satt.
- `scripts/tui-test.sh` kjører nerdr mot en falsk Claude og en isolert kjerne,
  i en egen tmux-server som bare er verten for nerdr. Den trenger tmux.
- `scripts/eksempel.sh` åpner appen mot en egen kjerne, til skjermbilder, med
  ett kort for hver tilstand. Fire ekte Claude-er jobber med nerdr i en klone
  under `~/.local/share/nerdr/eksempel`, og én falsk viser en feil. Kjernen og
  Claude-ene er borte etter `Cmd+Q`.
- `scripts/installer-test.sh` kjører installeringen og avinstalleringen mot en
  release i en lokal mappe og et falskt `HOME`.
- En tag som `v1.0.0` får `.github/workflows/release.yml` til å bygge binærene
  og legge dem i en release.
