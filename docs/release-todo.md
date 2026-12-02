# Før nerdr-app kan releases

`scripts/pakk-app.sh` lager `nerdr.app` med `nerdr-core` ved siden av appen,
signert ad hoc. Dette gjenstår før appen kan installeres hos andre.

- **Versjonen til kjernen.** TUI-en og appen kan ha hver sin `nerdr-core` mot
  samme socket, og den som starter først, bestemmer versjonen. Det trengs en
  versjonssjekk ved tilkobling med en tydelig feil, eller én felles binær.
- **Fonten.** `JetBrains Mono NL` legges i `Contents/Resources/` og lastes med
  `add_fonts`, så appen ikke faller tilbake til Menlo hos dem som ikke har den.
  Lisensen er OFL, og lisensteksten må ligge ved. `NERDR_FONT` går fortsatt foran.
- **Kommando.** `nerdr app [mappe]` i TUI-binæren, som kaller `open -a nerdr`.
- **Release og installer.** `release.yml` kjører `pakk-app.sh` for begge
  arkitekturene. `installer.sh` legger `nerdr.app` i `~/Applications`, og
  `avinstaller.sh` og `installer-test.sh` følger med.
- **README.** Når en release har appen med: et avsnitt om appen, installasjonen
  og et skjermbilde fra `scripts/eksempel.sh`. Før bildet tas, må eksempelet få
  et kort som spør (oppsettet til brukeren kan overstyre `--permission-mode`) og
  la være å laste hooks og plugins.

Appen installeres bare med `curl | sh`. `curl` setter ikke karanteneflagget, så
Gatekeeper slipper gjennom en app som er signert ad hoc, og Developer ID og
notarisering trengs ikke.
