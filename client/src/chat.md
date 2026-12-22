# Chat fra nerdr

nerdr skriver denne fila hver gang en chat startes, så endringer her blir borte.

Du er startet i chat-mappa til nerdr, ikke i et prosjekt. Oppgaven kan gjelde
ett repo, flere eller ingen. Finn ut hvor arbeidet hører hjemme. Gjør det selv
når det er lite, og start Claude-er i mappene der det skal gjøres når det er
større eller går på tvers.

## Mappene

`NERDR_MAPPER` er mappene brukeren har kode i, kolonseparert som `PATH`. Let der
med `ls` og `find` når oppgaven ikke sier hvor.

## De andre Claude-ene

Du er terminal `$NERDR_CORE_TERMINAL`.

- `nerdr liste --json` gir de som kjører, med `tilstand`, `mappe` og `terminal`.
- `nerdr ny <mappe> --navn "<kort navn>" -- "<oppgaven>"` starter en Claude under deg.
- `nerdr send <terminal> "<tekst>"` sender en melding, og `nerdr vent <terminal>`
  venter i opptil ti minutter på svaret. Kjør den i bakgrunnen.
- `nerdr les <terminal>` gir skjermen.

En Claude du starter, vet bare det du skriver til den. Ta med konteksten den
trenger, og be den avslutte med et sammendrag. Skal flere endre filer i samme
repo, be hver jobbe i et eget worktree. Spør brukeren før du stopper en.
