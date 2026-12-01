# Ideer for nerdr

Utkast fra 2026-12-01. Ingenting her er bestemt. Påstandene om Claude Code er sjekket
mot 2.1.332.

## Det viktigste, etter verdi delt på kostnad

1. **Vis det Claude-en sier om seg selv.** Claude Code sender `msg` i OSC 7501, og
   kjernen har det i `Status.message`. Ingen klient viser det, og `nerdr liste --json`
   har det ikke med.
   - `working`: hva den holder på med, som «Running nerdr-core ls --json …».
   - `blocked`: teksten i spørsmålet, som «trust this folder» eller «allow network:
     host». `kind` skiller `permission`, `question` og `auth`.
   - `done`: en egen tekst om turen som ble ferdig.

   Det erstatter ordene «spør» og «jobber», som ikke sier brukeren noe. Første steg:
   én avkortet linje under oppgaven på kort som spør, og feltet `melding` i JSON.
2. **`error` er en egen tilstand.** `kjerne/src/terminaler.rs:85` gjør `State::Error`
   om til `Klar`, så en Claude som stoppet på en API-feil, ser ferdig ut. Har du ikke
   sett den, blir den `◆` og står blant dem som venter, men uten grunn. Bedrock 403
   kommer trolig hit. Utløpt SSO (`cloud_credential_error`) kommer som `blocked
   kind=auth`. Første steg: et eget merke med feilteksten på kortet. En tast som
   sender «fortsett», kan komme etterpå.
3. **Neste som venter.** Prefikset og mellomrom går til den som har ventet lengst.
   Etter at du har svart, går den samme tasten til den neste. Første steg: hopp til
   den med lavest `changed` blant dem som venter, uten tilstand for å gå rundt.
4. **Agenter som en annen agent har startet, står under den.** Kjernen setter
   `NERDR_CORE_TERMINAL` i hver terminal. `nerdr ny` kan legge etiketten
   `nerdr.forelder` i samme `terminal.start`. Kortet til orkestratoren viser
   «3 av 5 ferdig», og barna brettes inn. Ett valg stopper hele bølgen.
5. **Fremdrift fra Claude Code.** Claude sender `progress` (andelen todos som er
   ferdige), og libghostty leser den, men kjernen kaster den. Et nytt felt i
   `Status` gir «3/7» på kortet uten hook. API-et vokser bare.
6. **Diffstat på kort i et worktree.** `git diff --shortstat` mot basen: «+120 −40,
   5 filer». Lokalt, og nerdr leser branchen allerede. Sammen med `done`-teksten
   svarer det på «er den ferdig, og er det noe å se på?».
7. **Nytt worktree fra popupen.** `claude -w <navn>` finnes, så nerdr trenger bare
   å sende flagget.

8. **Oppgaven følger med når samtalen går over til noe nytt.** Kortet viser tittelen
   Claude Code lager tidlig i samtalen, og den blir stående. Brukeren vil ikke endre
   den selv. Claude-en kan sette etiketten `nerdr.oppgave` på terminalen sin med
   `nerdr-core label $NERDR_CORE_TERMINAL nerdr.oppgave=…` når den skjønner at
   oppgaven er ny, og kortet viser etiketten foran tittelen. Det krever en linje i
   skillen eller i CLAUDE.md om når den skal gjøre det, og at begge klientene leser
   etiketten.

## Lagt bort, og hvorfor

- **Svare ja fra lista.** Dialogen har ingen y/n. Enter velger det som er markert,
  og det kan være «Yes, don't ask again». Tastene kan bindes om, og en ny dialog kan
  komme før tasten når fram. Esc for nei er trygt, men «neste som venter» og Enter
  inne i Claude-en koster bare ett tastetrykk mer, og da ser du hva du sier ja til.
  En `PermissionRequest`-hook er en tryggere vei, men mye arbeid.
- **Kostnad regnet fra `usage`.** Krever priser per modell, og Bedrock har egne.
  Statuslinja i Claude Code gir `total_cost_usd` og kontekst i prosent ferdig regnet,
  men da må installeren skrive i `settings.json`, der mange har sin egen statuslinje.
- **PR-status via `gh` på kortet.** Polling per branch er tregt og møter grensene i
  API-et. `oppstart:loop-pr` gjør jobben. Det holder at `nerdr liste --json` gir
  branch og terminal, så loopen kan sende til riktig Claude.
- **Rydde når branchen er flettet.** Squash-merge gjør at `git branch --merged` aldri
  slår til, så det krever `gh` eller en sjekk mot remote.
- **Aktivitetsstripe per kort.** Ny tegning, og «hvor lenge har den ventet på deg»
  sier det meste.
- **Issues, editor, menylinja, varsel til telefonen, andre agenter.** Utenfor det
  agentlista er til. Kjernen er allerede generisk, så andre agenter krever ingenting
  nå.

## Også verdt å se på

- **Stille heng.** `working` uten statusendring i over 20 minutter, som en Bash som
  henger.
- **Varsel og tall på Dock-ikonet i nerdr-app** når noen går over til å vente.
  Kjernen sender hendelsene allerede.
- **Forhåndsvisning av terminalen** i appen når musa står over et kort. Kjernen har
  observatører som ikke endrer størrelsen.
- **Et felt øverst med bare dem som venter**, over en lista der ingen flytter seg.
  Det gir faste plasser og det som haster, samtidig.

## Kan kuttes hvis de øverste kommer

- `kortdesign` og `oppgave`: høyden på kortet følger av tilstanden og meldingen.
- Sorteringen `aktivitet`: `prioritert` og «neste som venter» dekker den.
- `snarveier`: handlingene bak prefikset og `:` gjør det samme.
- `ramme`: tre varianter kan bli én.
- `prosjekt`: behold den til gruppering etter forelder er prøvd.

Merkene i JSON (`spør`, `jobber`) står, fordi felt bare legges til. Det er bare
teksten på kortene som går.
