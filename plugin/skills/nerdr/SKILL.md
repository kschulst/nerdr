---
name: nerdr
description: Les, start og snakk med de andre Claude-ene i nerdr, og vis brukeren en diff i nerdr-app. Bruk når brukeren viser til en annen sesjon eller Claude, som «spør den i api-repoet», «hva holder de andre på med», «la en annen Claude reviewe dette» eller «start tre Claude-er som …», og når brukeren vil se diffen eller reviewe en PR med deg, som «vis meg diffen».
allowed-tools: Bash(nerdr:*), Bash(printenv NERDR_CORE_TERMINAL)
---

Du er terminal !`printenv NERDR_CORE_TERMINAL`, og dette er !`nerdr --version`. Claude-ene i kjernen:

!`nerdr liste`

Kommandoene under kom i nerdr 0.21.0. Er versjonen over eldre, be brukeren oppdatere.

- `nerdr les <terminal>` gir skjermen, og `nerdr liste --json` tilstanden og
  mappa. `forelder` er den som startet Claude-en, så de med din terminal der
  er dine.
- `nerdr send <terminal> "<tekst>"` sender en melding med avsenderen foran, så
  `/kommandoer` blir vanlig tekst.
- `nerdr vent <terminal>` venter til turen er over og skriver svaret. Kjør den
  i bakgrunnen når du har annet å gjøre.
- `nerdr ny <mappe> --navn "<kort navn>" -- "<oppgaven>"` starter en Claude
  under deg. `--fortsett <id>` tar en samtale fra `nerdr samtaler`, og
  `--modell` velger modellen.
- `nerdr diff [mappe | pr-lenke]` viser diffen i nerdr-app, og kommentarene
  brukeren skriver der, kommer til deg som meldinger.

Den andre Claude-en vet bare det du skriver, så ta med konteksten den trenger,
og be den avslutte med et sammendrag. Skal flere endre filer i samme repo, be
hver jobbe i et eget worktree. Spør brukeren før du stopper en Claude.

Starter du flere som bygger det samme på hvert sitt sted:

- Bestem det som skal bli likt på tvers, som tekst, navn og testmønster, før du
  starter dem. Kommer det en ny beslutning, send den selv til alle det gjelder.
- Les kildene du peker til før du skriver oppgaven, og si hvilket krav som går
  foran når to kan stå mot hverandre.
- List det du antar finnes, og be dem sjekke at det stemmer.
