# nerdr-app etter 0.15

0.15.0 er den første releasen med `nerdr.app`. `scripts/pakk-app.sh` lager den,
`release.yml` legger den i pakken, og `installer.sh` legger den i
`~/Applications`. Appen installeres bare med `curl | sh`. `curl` setter ikke
karanteneflagget, så Gatekeeper slipper gjennom en app som er signert ad hoc,
og Developer ID og notarisering trengs ikke.

Er kjernen en annen versjon enn nerdr, sier TUI-en og appen fra og viser til
`nerdr oppgrader`.

- **Skjermbilde.** Fra `scripts/eksempel.sh`, øverst i README. Før bildet tas,
  må eksempelet få et kort som spør (oppsettet til brukeren kan overstyre
  `--permission-mode`) og la være å laste hooks og plugins.
- **Kommando.** `nerdr app [mappe]` i TUI-binæren, som kaller `open -a nerdr`.
