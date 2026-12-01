# Før nerdr-app kan releases

`scripts/app-dev.sh` lager en `nerdr dev.app` som bare er et script rundt
release-bygget i repoet. Den virker på maskinen den er laget på. Dette gjenstår
før appen kan installeres hos andre.

- **Ekte bundle.** `nerdr-app` og `nerdr-core` kopieres inn i
  `Contents/MacOS/`, der `kjerne::kobling::binær()` finner kjernen ved siden av
  appen. Signeres ad hoc med `codesign -s - --deep` etter at bundelen er satt
  sammen, ellers starter den ikke på Apple Silicon.
- **Mappa appen står i.** En app fra Dock eller Finder står i `/`, og dev-versjonen
  går til hjemmemappa før den starter appen. Appen må selv bruke `$HOME` når den
  ikke får en mappe. Miljøet fra skallet henter den allerede (`shell_env.rs`).
- **Versjonen til kjernen.** TUI-en og appen kan ha hver sin `nerdr-core` mot
  samme socket, og den som starter først, bestemmer versjonen. Det trengs en
  versjonssjekk ved tilkobling med en tydelig feil, eller én felles binær.
- **Fonten.** `JetBrains Mono NL` legges i `Contents/Resources/` og lastes med
  `add_fonts`, så appen ikke faller tilbake til Menlo hos dem som ikke har den.
  Lisensen er OFL.
- **Kommando.** `nerdr app [mappe]` i TUI-binæren, som kaller `open -a nerdr`.
- **Release og installer.** `release.yml` bygger og pakker `nerdr.app` for begge
  arkitekturene. `installer.sh` legger den i `~/Applications`, og
  `avinstaller.sh` og `installer-test.sh` følger med.
- **Nedlasting i nettleser.** Gatekeeper stopper en usignert app med
  karanteneflagg. `curl | sh` gir ikke flagget. Developer ID og notarisering
  trengs bare hvis appen skal lastes ned som `.dmg` eller via Homebrew.
