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

- **Se hvem som kjører:** `nerdr liste --json` gir `tilstand`, `mappe`, `samtale`
  og `terminal`.
- **Starte:** `nerdr ny <mappe> --json --navn "<kort navn>" -- "<oppgaven>"` gir
  terminalen, med navnet i agentlista og oppgaven som første melding.
  `nerdr ny --fortsett <id>` fortsetter en samtale fra `nerdr samtaler`.
  `--modell <modell>` velger modellen, som `claude --model`.
- **Lese:** `nerdr-core read <terminal> --lines 200` gir skjermen. Hele samtalen
  ligger i `~/.claude/projects/<mappe med / og . byttet til ->/<samtale>.jsonl`,
  og svaret står sist.
- **Sende:** `nerdr-core send <terminal> "<tekst>" --enter`. Skriv på én linje,
  for et linjeskift sender meldingen. Mottakeren ser `[nerdr from <din terminal>]`
  foran teksten, også på oppgaven fra `nerdr ny`. Det gjør `/kommandoer` til
  vanlige meldinger, så de virker ikke.
- **Vente på svar:** `nerdr-core wait <terminal> --status idle,done --since-input --timeout 600`,
  og les så svaret.

En Claude du starter, vet bare det du skriver til den. Ta med konteksten den
trenger, og be den avslutte med et sammendrag. Skal flere endre filer i samme
repo, be hver jobbe i et eget worktree.

Send ikke til en Claude som `spør`, for da blir teksten svaret på spørsmålet.
Skriv aldri til din egen terminal, og spør brukeren før du stopper en.
