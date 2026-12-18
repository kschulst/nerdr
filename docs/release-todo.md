# nerdr-app etter 0.15

0.15.0 er den første releasen med `nerdr.app`. `scripts/pakk-app.sh` lager den,
`release.yml` legger den i pakken, og `installer.sh` legger den i
`~/Applications`. Appen installeres bare med `curl | sh`. `curl` setter ikke
karanteneflagget, så Gatekeeper slipper gjennom en app som er signert ad hoc,
og Developer ID og notarisering trengs ikke.

Er kjernen en annen versjon enn nerdr, sier TUI-en og appen fra og viser til
`nerdr oppgrader`.
