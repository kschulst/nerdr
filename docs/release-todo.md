# nerdr-app etter 0.15

0.15.0 er den første releasen med `nerdr.app`. `scripts/pakk-app.sh` lager den,
`release.yml` legger den i pakken, og `installer.sh` legger den i
`~/Applications`. Appen installeres bare med `curl | sh`. `curl` setter ikke
karanteneflagget, så Gatekeeper slipper gjennom en app som er signert ad hoc,
og Developer ID og notarisering trengs ikke.

- **README.** Et avsnitt om appen og et skjermbilde fra `scripts/eksempel.sh`.
  Før bildet tas, må eksempelet få et kort som spør (oppsettet til brukeren kan
  overstyre `--permission-mode`) og la være å laste hooks og plugins.
- **Kommando.** `nerdr app [mappe]` i TUI-binæren, som kaller `open -a nerdr`.
- **Versjonen til kjernen, før 0.16.** En kjerne som kjører, står igjen når
  nerdr oppdateres, og TUI-en og appen kobler seg til den. `hello` stopper en
  annen protokollversjon, men innenfor samme versjon kan noe nytt feile til
  kjernen startes på nytt. Det trengs en versjonssjekk ved tilkobling med en
  tydelig feil.
