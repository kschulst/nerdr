---
name: nerdr
description: Les og styr de andre Claude-ene i nerdr. Bruk når brukeren viser til en annen sesjon eller Claude, som «spør den i awl-monorepo», «hva holder de andre på med», «la en annen Claude reviewe dette» eller «start 10 sesjoner som …», og når brukeren vil se diffen eller reviewe en PR i nerdr, som «vis diffen i nerdr» eller «la meg reviewe PR-en i jetdiff».
allowed-tools: Bash(nerdr:*), Bash(nerdr-core read:*), Bash(nerdr-core send:*), Bash(nerdr-core wait:*), Bash(nerdr-core ls:*), Bash(printenv NERDR_CORE_TERMINAL)
---

Du er terminal !`printenv NERDR_CORE_TERMINAL`. Claude-ene i kjernen:

!`nerdr liste`

Står det panes som `%4` over, er `nerdr` i PATH en gammel versjon for tmux.
Si fra til brukeren, og bruk ikke tmux.

- **Lese:** `nerdr liste --json` gir `tilstand`, `mappe`, `samtale` og
  `terminal`. `forelder` er terminalen til Claude-en som startet den med
  `nerdr ny`, så de med din terminal der er de du har startet.
  `nerdr-core read <terminal> --lines 200` gir skjermen. Hele samtalen ligger i
  `~/.claude/projects/<mappe med / og . byttet til ->/<samtale>.jsonl`, og
  svaret står sist.
- **Sende:** `nerdr-core send <terminal> "<tekst>" --enter`. Skriv på én linje,
  for et linjeskift sender meldingen. Mottakeren ser `[nerdr from <din terminal>]`
  foran teksten, også på oppgaven fra `nerdr ny`. Det gjør `/kommandoer` til
  vanlige meldinger, så de virker ikke.
- **Starte:** `nerdr ny <mappe> --json --navn "<kort navn>" -- "<oppgaven>"`
  gir terminalen, med navnet i agentlista og oppgaven som første melding. Den
  får deg som `forelder`, og i nerdr-app står den under deg når kull er slått
  på. `nerdr ny --fortsett <id>` fortsetter en samtale fra `nerdr samtaler`.
  `--modell <modell>` velger modellen, som `claude --model`. For å bytte modell
  på en som kjører, spør brukeren, stopp den og fortsett samtalen med `--modell`.
- **Diff:** `nerdr diff`, `nerdr diff <mappe>` eller `nerdr diff <lenke til en PR>`
  viser diffen i nerdr-app i terminalen din, og kommentarene brukeren skriver
  der, kommer til deg som meldinger. Bruk den når brukeren vil se over
  endringene eller reviewe en PR sammen med deg.
- **Vente på svar:** `nerdr-core wait <terminal> --status idle,done --since-input --timeout 600`,
  og les så svaret.
- **Andre områder:** lista over har bare Claude-ene i ditt område. `nerdr kjerner`
  lister områdene, og `nerdr --kjerne <navn> liste` viser Claude-ene i et annet.
  Start ingenting der uten at brukeren har bedt om det.

Den andre Claude-en vet bare det du skriver til den, så ta med konteksten den
trenger, og be den avslutte med et sammendrag. Skal flere endre filer i samme
repo, be hver jobbe i et eget worktree.

Starter du flere som bygger det samme på hvert sitt sted, skriv oppgavene slik:

- Bestem det som skal bli likt på tvers før du starter dem, som tekst til
  brukeren, hendelser, navn og testmønster. Kommer det en ny beslutning
  underveis, send den selv til alle det gjelder. Brukeren skal ikke måtte bære
  den mellom dem.
- Les kildene du peker til før du skriver oppgaven, så den ikke motsier dem.
  Gi ikke to krav som kan stå mot hverandre uten å si hvilket som går foran.
- List det du antar finnes, som inngangene til en side, og be den sjekke at de
  stemmer. Si hva som må verifiseres mot kilden eller prod før den er ferdig.

Send ikke til en Claude som `spør`, for da blir teksten svaret på spørsmålet.
Skriv aldri til din egen terminal, og spør brukeren før du stopper en.
