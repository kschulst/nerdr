# Fork av nerdr

Mappa finnes bare på branchen `fork` i `kschulst/nerdr`, og kommer aldri med i en PR
til `nicolayro/nerdr`.

## Oppsett

| Sti | Branch | Brukes til |
| --- | --- | --- |
| `~/git/nerdr` | `main` og `feature/*` | utvikling. `main` følger `upstream/main` og har ingen egne commits |
| `~/git/nerdr-fork` | `fork` | den versjonen som kjøres til daglig: `upstream/main` pluss egne endringer |

- `origin` er `kschulst/nerdr` og `upstream` er `nicolayro/nerdr`. Push til `upstream` er slått av.
- `~/.local/bin/nerdr` og `nerdr-core` peker på `~/git/nerdr-fork/target/release`.
  De står før `~/opt/bin` i PATH, så den installerte versjonen fra `installer.sh` står urørt der som reserve.
- `~/Applications/nerdr-fork.app` starter `nerdr-app` fra det samme bygget mot kjernen `default`.
  Ikonet er `fork/ikon.svg`. Det tegnes til PNG med `qlmanage -t -s 1024 -o <mappe> fork/ikon.svg`
  og appen lages med `nerdr-fork app`.
- `nerdr-fork app` kjører upstream sin `scripts/app-dev.sh` og retter bundlen etterpå: bundle-ID-en
  `io.github.nicolayro.nerdr.fork` og `NERDR_APP_BUNDLE` i startscriptet. Med den starter appen seg på
  nytt som `nerdr-fork.app` etter kjernebytte og oppdatering (`relaunch_target()` i `app/src/update.rs`).
  Forkens endringer utenfor `fork/` er bare den funksjonen og kallet til den i `relaunch`.

## Ta inn nye endringer fra Nicolai

`.zshrc` kjører `nerdr-fork varsle`, som skriver én linje når det finnes en nyere release upstream.

```
nerdr-fork status      # hva er nytt upstream, og hva er egne commits
nerdr-fork oppdater    # merger origin/fork og upstream/main inn i fork, bygger og pusher
```

`oppdater` tar inn `origin/fork` før upstream, så endringer pushet fra en annen maskin kommer med. Er `nerdr-fork` selv endret der, fortsetter den nye versjonen.
Bygget kjøres fra worktreet, så `rust-toolchain.toml` velger toolchain uansett hvor kommandoen startes.

Har kjernen fått ny versjon, sier `oppdater` fra. Da startes kjernen på nytt med `nerdr oppgrader`.

## Ny feature

```
git -C ~/git/nerdr switch -c feature/<navn> main    # main er oppdatert med git pull
# … endre, og kjør sjekkene i CLAUDE.md …
git -C ~/git/nerdr push -u origin feature/<navn>
```

- Vil du bruke featuren selv: `git -C ~/git/nerdr-fork merge feature/<navn>`, så `nerdr-fork bygg`.
- `gh pr create` lager PR-er i forken, fordi `gh repo set-default` er `kschulst/nerdr`.
- PR til Nicolai lages eksplisitt: `gh pr create --repo nicolayro/nerdr --head kschulst:feature/<navn>`.

Eksperimenter som endrer `core/` BØR kjøres mot en egen kjerne, så de ikke treffer Claude-ene i `default`:
`NERDR_CORE_SESSION=eksperiment cargo run`.
