---
name: nerdr
description: Les og styr de andre Claude-ene i nerdr. Bruk når brukeren viser til en annen sesjon eller Claude, som «spør den i awl-monorepo», «hva holder de andre på med», «la en annen Claude reviewe dette» eller «start 10 sesjoner som …».
allowed-tools: Bash(nerdr:*), Bash(nerdr-core read:*), Bash(nerdr-core send:*), Bash(nerdr-core wait:*), Bash(echo $NERDR_CORE_TERMINAL)
---

Du er terminal !`echo $NERDR_CORE_TERMINAL`. Claude-ene i nerdr:

!`nerdr liste`

- **Lese:** `nerdr liste --json` gir `tilstand`, `mappe` og `samtale`.
  `nerdr-core read <id> --lines 200` gir skjermen. Hele samtalen ligger i
  `~/.claude/projects/<mappe med / og . byttet til ->/<samtale>.jsonl`, og
  svaret står sist.
- **Sende:** `nerdr-core send <id> "<tekst>" --enter`. Teksten limes inn som
  den er, så den kan ha flere linjer. Uten `--enter` blir teksten stående i
  feltet til brukeren leser den og sender selv.
- **Starte:** `nerdr ny <mappe> --json --navn "<kort navn>" -- "<oppgaven>"`
  gir terminalen (`terminal`), med navnet på sesjonen (`sesjon`) og i
  agentlista, og oppgaven som første melding. `nerdr ny --fortsett <id>` fortsetter en samtale fra
  `nerdr samtaler`.
- **Vente på svar:** `nerdr-core wait <id> --status idle,done --since-input
  --timeout 900` rett etter `send`. Den skriver tilstanden den kom til, og
  feiler med en melding hvis tiden går ut eller Claude-en avslutter. Les så
  svaret. Bruk
  `--status idle` uten `--since-input` for en Claude som nettopp er startet.

`<id>` er `terminal` fra `nerdr liste --json`, som `t3`.

Den andre Claude-en vet bare det du skriver til den, så ta med konteksten den
trenger, og be den avslutte med et sammendrag. Skal flere endre filer i samme
repo, be hver jobbe i et eget worktree.

Send ikke til en Claude når `tilstand` er `venter`, for da blir teksten svaret
på spørsmålet. Brukeren bytter selv til den og svarer. Skriv aldri til din
egen terminal, og spør brukeren før du stopper en terminal.
