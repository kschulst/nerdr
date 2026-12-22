---
name: nerdr
description: Les, start og snakk med de andre Claude-ene i nerdr, og vis brukeren en diff. Bruk når brukeren viser til en annen sesjon eller Claude, som «spør den i api-repoet», «hva holder de andre på med» eller «start tre Claude-er som …», og når brukeren vil se diffen eller reviewe en PR med deg.
allowed-tools: Bash(nerdr liste:*), Bash(nerdr kjerner:*), Bash(nerdr les:*), Bash(nerdr send:*), Bash(nerdr vent:*), Bash(nerdr ny:*), Bash(nerdr diff:*), Bash(printenv NERDR_CORE_TERMINAL)
---

Du er terminal !`printenv NERDR_CORE_TERMINAL`. Claude-ene i kjernen:

!`nerdr liste`

- `nerdr les <terminal>` gir skjermen. I `nerdr liste --json` er de med din
  terminal som `forelder` de du har startet.
- `nerdr send <terminal> "<tekst>"` sender en melding. Avsenderen står foran,
  så `/kommandoer` virker ikke.
- `nerdr vent <terminal>` venter i opptil ti minutter på svaret på meldingen
  din, og skriver det. Kjør den i bakgrunnen.
- `nerdr ny <mappe> --navn "<kort navn>" -- "<oppgaven>"` starter en Claude
  under deg.
- `nerdr diff [mappe | pr-lenke]` viser diffen i nerdr-app, og kommentarene
  brukeren skriver der, kommer til deg som meldinger.

Lista har bare Claude-ene i ditt område. `nerdr kjerner` viser områdene, og
`nerdr liste --kjerne <navn>` Claude-ene i et annet. Start ingenting der uten at
brukeren har bedt om det. Resten står i `nerdr --help`.

Start en Claude bare når brukeren har bedt om det. Er det uklart om brukeren
mener en som kjører eller en ny, spør. De som kjører, er brukerens egne, så send
bare til en av dem når brukeren peker på den. Den andre vet bare det du
skriver, så ta med konteksten og be om et sammendrag til slutt. Flere i samme
repo jobber i hvert sitt worktree. Spør brukeren før du stopper en.

Bygger flere det samme, bestem det som skal være likt, som tekst, navn og
testmønster, før du starter dem, og send nye beslutninger til alle selv. Les
kildene du peker til, si hvilket krav som går foran når to kan stå mot
hverandre, og be dem sjekke det du antar finnes.
