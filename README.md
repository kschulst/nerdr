# nerdr

Kjører du flere Claude Code samtidig, er det lett å miste oversikten over hvem
som venter på deg. nerdr samler dem i ett vindu. Du ser hvem som spør om noe,
hvem som er ferdig og hvem som jobber, og klikker deg inn i den du vil.

Claude-ene kjører videre når du lukker vinduet, og er der når du åpner det igjen.

![nerdr med sju Claude-er, der én spør, to er ferdige og én jobber](docs/nerdr-app.png)

## Installer

```
curl -fsSL https://github.com/nicolayro/nerdr/releases/latest/download/installer.sh | sh
```

Du trenger macOS eller Linux og [Claude Code](https://claude.com/claude-code). Kjør den samme
kommandoen for å oppdatere, eller si ja til varselet i appen, som gjør det for deg.
Er kjernen en annen versjon etterpå, bytter `nerdr oppgrader` eller «Bytt kjerne» i
appen til den nye. Terminalene kjører videre, også det som holder på.

På Linux trenger appen disse pakkene. `mesa-vulkan-drivers` er Vulkan-driveren for Intel
og AMD.

- Ubuntu: `sudo apt install libxcb1 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libfontconfig1 libvulkan1 mesa-vulkan-drivers`
- Fedora: `sudo dnf install libxcb libxkbcommon libxkbcommon-x11 libwayland-client fontconfig vulkan-loader mesa-vulkan-drivers`

## Kom i gang

1. Åpne nerdr fra Spotlight på macOS eller appmenyen på Linux, eller skriv `nerdr` i en
   terminal.
2. Trykk `Cmd+N`, eller klikk «Ny oppgave» øverst i lista. Skriv noen bokstaver
   av mappa og trykk `⏎`, så starter Claude der.
3. Eller trykk `Cmd+Shift+N` og skriv hva du vil ha gjort. Claude finner mappa selv.
4. Start gjerne et par til. Fargen på kortet sier hvordan det går:

| | |
| --- | --- |
| oransje | spør om noe |
| blå | er ferdig, og du har ikke sett det |
| rød | har stoppet på en feil |
| grønn | jobber |

De som er ferdige og som du har sett, står nederst.

## Taster

På Linux er `Cmd` byttet med `Alt`, også i «Kom i gang». Unntakene er `Ctrl+Shift+T` for
nytt skall, `Ctrl+Shift+Q` for avslutt og `Ctrl` for innstillinger og skrift.

| | |
| --- | --- |
| `Cmd+N` | ny Claude i en mappe |
| `Cmd+Shift+N` | ny Claude med oppgaven først |
| `Cmd+E` | finn en sesjon, som kjører eller er lukket |
| `Cmd+R` | søk i alt du og Claude skrev |
| `Cmd+T` | nytt skall i mappa du står i |
| `Cmd+1`–`9` | kort nummer 1–9 |
| `Cmd+H` `J` `K` `L` eller `Cmd+piler` | terminalen ved siden av. Lengst til venstre går du inn i lista, der `↑` `↓` går mellom agentene så lenge du holder `Cmd` |
| `Cmd+S` | skjul eller vis lista |
| `Cmd+,` | innstillinger |
| `Cmd+?` | alle taster |
| `Cmd+pluss` `Cmd+minus` `Cmd+0` | større, mindre eller vanlig skrift |
| `Cmd+Q` | avslutt, Claude-ene kjører videre |

Krysset på et kort stopper Claude-en med en gang, uten å spørre.

## Godt å vite

- nerdr ser bare Claude-er som er startet i nerdr.
- Mappevelgeren søker i mappene du har brukt Claude i og under `~`.
  `NERDR_MAPPER=~/git:~/kode` i skallets oppstartsfil gjør at den bare søker der.
  På macOS søker den ikke i Skrivebord, Dokumenter, Nedlastinger, Bilder, Musikk
  og Filmer, for da spør macOS om tilgang. Står en av dem i `NERDR_MAPPER`, søker den der.
- nerdr er en terminal, så macOS spør i nerdrs navn når noe som kjører i den leser
  en beskyttet mappe. Det slipper du ved å gi nerdr «Full disktilgang» under
  Personvern og sikkerhet, slik som for andre terminaler.
- Det eneste nettverkskallet er at appen spør GitHub om siste release én gang i
  timen, og bare når du har sagt ja. nerdr oppdaterer seg ikke uten at du ber om det.

## I terminalen

`nerdr` i en terminal åpner appen. `nerdr --tui` gir den samme lista som et TUI
i terminalfanen. TUI-et vedlikeholdes, men nye funksjoner kommer bare i appen.
`nerdr` har også kommandoer for script og agenter, som
`nerdr liste --json`. Alt står i [docs/terminal.md](docs/terminal.md).

## Claude-er som styrer Claude-er

Pluginen nerdr lærer en Claude å bruke disse kommandoene: lese hva de andre
holder på med, sende dem meldinger og vente på svaret, starte nye med
`nerdr ny` og vise deg diffen med `nerdr diff`. En Claude den starter, står
under den i lista når kull er slått på i innstillingene. Installer den i
Claude Code med

```
/plugin install nerdr --marketplace nicolayro/nerdr
```

Skillen står i [plugin/skills/nerdr](plugin/skills/nerdr/SKILL.md).

## Avinstaller

```
curl -fsSL https://github.com/nicolayro/nerdr/releases/latest/download/avinstaller.sh | sh
```

Innstillingene i `~/.config/nerdr` og `~/.local/share/nerdr` står igjen, og kan slettes.

## Bygge fra kildekoden

Krever [rustup](https://rustup.rs), som henter Rust-versjonen i `rust-toolchain.toml`
selv, og Zig 0.17 for å bygge libghostty-vt til `nerdr-core`. Byggingen sier fra hvis Zig
er for gammel.

Appen trenger i tillegg disse pakkene på Linux, med Vulkan for å tegne:

- Fedora: `sudo dnf install gcc libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel fontconfig-devel vulkan-loader mesa-vulkan-drivers`
- Debian og Ubuntu: `sudo apt install build-essential libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libfontconfig-dev libvulkan1 mesa-vulkan-drivers`

```
core/scripts/fetch-ghostty.sh
cargo build --release
```

Legg `nerdr`, `nerdr-core` og `nerdr-tui` fra `target/release` i samme mappe i
`PATH`, eller sett `NERDR_CORE`. Appen bygges for seg, se [app/README.md](app/README.md).
På Linux starter `nerdr` den `nerdr-app` som ligger ved siden av, ellers den i `PATH`.
Bygg den med `cargo build --release -p nerdr-app`.

## Utvikle

- `cargo run -p nerdr-tui` starter TUI-et, og `scripts/app.sh` appen. Testene og
  `scripts/tui-test.sh` bygger kjernen i `target/kjerne` når `NERDR_CORE` ikke
  er satt.
- `scripts/tui-test.sh` kjører nerdr mot en falsk Claude og en isolert kjerne,
  i en egen tmux-server som bare er verten for nerdr. Den trenger tmux.
- `scripts/eksempel.sh` åpner appen mot en egen kjerne, til skjermbilder, med
  ekte Claude-er som spør, jobber og er ferdige. `NERDR_EKSEMPEL=~/git` gir
  stien `~/git/nerdr` i Claude Code, som i `docs/nerdr-app.png`.
- `scripts/installer-test.sh` kjører installeringen og avinstalleringen mot en
  release i en lokal mappe og et falskt `HOME`.
- En tag som `v1.0.0` får `.github/workflows/release.yml` til å bygge nerdr og
  appen og legge dem i en release.
