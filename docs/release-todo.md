# Før nerdr-app kan releases

`scripts/pakk-app.sh` lager `nerdr.app` med `nerdr-core` ved siden av appen,
signert ad hoc, og JetBrains Mono NL er bygget inn i appen. `release.yml` legger
appen i pakken, og `installer.sh` legger den i `~/Applications`. Dette gjenstår
før appen kan installeres hos andre.

- **Kommando.** `nerdr app [mappe]` i TUI-binæren, som kaller `open -a nerdr`.
- **README.** Når en release har appen med: et avsnitt om appen, installasjonen
  og et skjermbilde fra `scripts/eksempel.sh`. Før bildet tas, må eksempelet få
  et kort som spør (oppsettet til brukeren kan overstyre `--permission-mode`) og
  la være å laste hooks og plugins.

Appen installeres bare med `curl | sh`. `curl` setter ikke karanteneflagget, så
Gatekeeper slipper gjennom en app som er signert ad hoc, og Developer ID og
notarisering trengs ikke.

## Før neste oppdatering

En kjerne som kjører, står igjen når nerdr oppdateres, og TUI-en og appen kobler
seg til den. `hello` stopper en annen protokollversjon, men innenfor samme
versjon kan noe nytt feile til kjernen startes på nytt. Det trengs en
versjonssjekk ved tilkobling med en tydelig feil, før releasen etter den første
med appen.
