#!/bin/sh
# Kjører nerdr inne i én tmux-server og lar den vise en annen, med et falskt
# sesjonsregister. Ingenting av det er brukerens eget. Bygg med `cargo build`
# først. Stopper ved første sjekk som feiler, skriver den ut med skjermen til
# nerdr og går ut med 1. Sjekkene bygger på hverandre, så de etter en feil
# sier lite.
HER=$(cd "$(dirname "$0")" && pwd)
ROT=$(cd "$HER/.." && pwd -P)
NERDR=$ROT/target/debug/nerdr
FALSK=$HER/falsk-claude.sh
KONFIG=$(mktemp -d)
# Egne servere for hver kjøring, så to kjøringer samtidig, som fra to
# worktrees, ikke dreper hverandres.
MAAL=nerdr-maal-$$
VERT=nerdr-vert-$$
TOM=nerdr-tom-$$
antall=0

maal() { tmux -L "$MAAL" "$@"; }
vert() { tmux -L "$VERT" "$@"; }
tast() { tmux -L "$VERT" send-keys -t vert "$@"; }
klikk() { tast -l "$(printf '\033[<0;%s;%sM\033[<0;%s;%sm' "$1" "$2" "$1" "$2")"; }
hjul() { tast -l "$(printf '\033[<%s;%s;%sM' "$1" "$2" "$3")"; }
beveg() { tast -l "$(printf '\033[<35;%s;%sM' "$1" "$2")"; }
# dra <fra x> <fra y> <til x> <til y>, med venstre knapp.
dra() { tast -l "$(printf '\033[<0;%s;%sM\033[<32;%s;%sM\033[<0;%s;%sm' "$1" "$2" "$3" "$4" "$3" "$4")"; }
skjerm() { vert capture-pane -p -t vert; }
vert_har() { vert capture-pane -p -t "$1" | grep -Eq -- "$2"; }

# Kjører resten av argumentene på nytt til de lykkes, i opptil fire sekunder.
# Lista fra registeret leses hvert annet sekund, så det må være lenger enn det.
sjekk() {
  hva=$1
  shift
  antall=$((antall + 1))
  i=0
  until "$@" > /dev/null 2>&1; do
    i=$((i + 1))
    if [ $i -ge 80 ]; then
      echo "FEIL i sjekk $antall: $hva"
      echo "  ($*)"
      skjerm | sed 's/^/  │/'
      exit 1
    fi
    sleep 0.05
  done
}

linje_har() { skjerm | sed -n "$1p" | grep -Eq -- "$2"; }
linje_mangler() { ! linje_har "$@"; }
linje_med_farger_har() { vert capture-pane -p -e -t vert | sed -n "$1p" | grep -Fq -- "$2"; }
# Panen ved siden av har sitt eget oransje ●, men aldri et grønt ◐.
gronn_glyf() { linje_med_farger_har "$1" '38;5;108m◐'; }
har() { skjerm | grep -Eq -- "$1"; }
under_toppen_har() { skjerm | sed 1,3d | grep -Eq -- "$1"; }
mangler() { ! har "$1"; }
i_pane() { maal capture-pane -p -t "$1" | grep -qF -- "$2"; }
ikke_i_pane() { ! i_pane "$@"; }
# Kolonnen, fra 1, til navnet i fane nummer to, eller til × etter det, som står
# der også når den ikke vises. Navnene på vinduene endrer seg med programmet som
# kjører, så de kan ikke letes fram.
fane_to() {
  skjerm | sed -n 2p | perl -CSA -Mutf8 -ne 'BEGIN { $hva = shift } /││ +\S+ +[^ ]+ +(?:× +)?(\S+ [^ ]+)/ and print $hva eq "navn" ? $-[1] + 1 : $+[1] + 2' "$1"
}
# Kolonnen, fra 1, der teksten starter på linja, regnet i tegn.
kolonne() { skjerm | sed -n "$1p" | perl -CSA -e '$s = shift; while (<STDIN>) { print index($_, $s) + 1 }' "$2"; }
er() {
  forventet=$1
  shift
  [ "$("$@")" = "$forventet" ]
}
inneholder() { case $1 in *"$2"*) ;; *) return 1 ;; esac; }
linjer() {
  n=$1
  shift
  [ "$("$@" | wc -l | tr -d ' ')" = "$n" ]
}
tell() { skjerm | grep -o -- "$1" | wc -l | tr -d ' '; }
dimensjon() { maal display-message -p -t "$1" '#{window_width}x#{window_height}'; }
pane_indeks() { maal display-message -p -t alfa:0 '#{pane_index}'; }
vindu_indeks() { maal display-message -p -t alfa '#{window_index}'; }
side_om_side() { maal display-message -p -t alfa:0 '#{window_layout}' | grep -q '{'; }
# Linja, fra 1, der teksten står første gang.
rad_med() { skjerm | grep -n -- "$1" | head -1 | cut -d: -f1; }
# klikk_paa <tekst>, midt i teksten der den står første gang.
klikk_paa() {
  rad=$(rad_med "$1")
  klikk "$(($(kolonne "$rad" "$1") + 1))" "$rad"
}
zoom() { maal display-message -p -t alfa:0 '#{window_zoomed_flag}'; }
mapper() { maal list-panes -t "$1" -F '#{pane_current_path}' | sort -u; }
sett_er_tall() { maal show-options -p -t "$1" -v @nerdr-sett | grep -Eq '^[0-9]+$'; }
samme_storrelser() { [ ! -s "$KONFIG/storrelser" ] || ! grep -vxFf "$KONFIG/for" "$KONFIG/storrelser"; }
uten_klienter() { [ -z "$(tmux -L "${1:-$MAAL}" list-clients)" ]; }
klienter() { maal list-clients | wc -l | tr -d ' '; }
uten_storrelse() { maal list-clients -F '#{client_flags}' | grep -q ignore-size; }
med_storrelse() { ! uten_storrelse; }
uten_sesjon() { ! maal has-session -t "=$1" 2>/dev/null; }
# Linja, fra 1, der teksten står først på skjermen.
linja_med() { skjerm | grep -n -- "$1" | head -1 | cut -d: -f1; }
# Tastene går til lista når nerdr ikke viser markøren til panen.
i_lista() { er 0 vert display-message -p -t vert '#{cursor_flag}'; }
i_panen() { er 1 vert display-message -p -t vert '#{cursor_flag}'; }
nerdr() { XDG_DATA_HOME=$KONFIG/data CLAUDE_CONFIG_DIR=$KONFIG "$NERDR" "$@" 2>&1; }
gruppert() { nerdr -L "$MAAL" liste | awk 'NF == 1 { printf "%s: ", $1 } NF > 1 { printf "%s %s, ", $1, $3 }'; }
fra_json() { nerdr -L "$MAAL" liste --json | grep -o "\"$1\":\"[a-zæøå]*\"" | cut -d'"' -f4 | tr '\n' ' '; }
sett_i_json() { nerdr -L "$MAAL" liste --json | grep -o '"sett":[0-9]' | wc -l | tr -d ' '; }

# registrer <fil> <sesjon> <status> [flere JSON-felt]
#
# Tiden er i millisekunder, som fra Claude Code. Med hele sekunder kan en
# Claude bli ferdig før du sist var inne i den, og bli ledig.
registrer() {
  pane=$(maal display-message -p -t "$2" '#{pane_id}')
  printf '{"tmux":"%s:@0.%s","status":"%s","updatedAt":%s%s}' \
    "$2" "$pane" "$3" "$(perl -MTime::HiRes=time -e 'printf "%d", time * 1000')" "$4" > "$KONFIG/sessions/$1.json"
}
# En sesjon som kommer og går, får nerdr til å liste med en gang, så testen
# slipper å vente på intervallet.
list_straks() {
  maal new-session -d -s puff /bin/cat
  maal kill-session -t puff
}

mkdir "$KONFIG/sessions"
# Først i PATH for nerdr, så det testen kopierer, ikke havner på utklippstavla.
mkdir "$KONFIG/bin"
printf '#!/bin/sh\ncat > "%s/kopiert"\n' "$KONFIG" > "$KONFIG/bin/pbcopy"
chmod +x "$KONFIG/bin/pbcopy"
# HOME for nerdr, så mappevelgeren viser disse mappene og ikke brukerens egne.
mkdir -p "$KONFIG/git/prosjekt.ny" "$KONFIG/git/annet" "$KONFIG/kode/tredje"
# Et prosjekt dypere nede, som en app i et monorepo, og et som er lastet ned.
mkdir -p "$KONFIG/git/annet/apps/web/node_modules/pakke"
touch "$KONFIG/git/annet/apps/web/package.json" "$KONFIG/git/annet/apps/web/node_modules/pakke/package.json"
# En samtale uten meldinger i en mappe utenfor NERDR_MAPPER, som mappevelgeren
# viser. Den er et minutt gammel, så annet er brukt sist. Linux gir filer som
# skrives rett etter hverandre, samme endringstid, så rekkefølgen de skrives i,
# er ikke nok.
mkdir -p "$KONFIG/eget" "$KONFIG/projects/eget"
printf '{"type":"user","cwd":"%s"}\n' "$KONFIG/eget" > "$KONFIG/projects/eget/tom.jsonl"
perl -e '$t = time - 60; utime $t, $t, @ARGV' "$KONFIG/projects/eget/tom.jsonl"
# En tidligere samtale i annet, og en tom en som ikke skal vises.
mkdir -p "$KONFIG/projects/annet"
printf '{"type":"user","cwd":"%s"}\n{"type":"ai-title","aiTitle":"Fiks testene"}\n' "$KONFIG/git/annet" > "$KONFIG/projects/annet/abc-123.jsonl"
printf '{"type":"user","cwd":"%s"}\n{"type":"last-prompt"}\n' "$KONFIG/git/annet" > "$KONFIG/projects/annet/tom.jsonl"
# Mappa til alfa og gamma, med samme navn og branch uansett hvilket worktree
# og branch testen kjøres fra.
mkdir -p "$KONFIG/nerdr/.git"
echo 'ref: refs/heads/main' > "$KONFIG/nerdr/.git/HEAD"
MAPPE=$(cd "$KONFIG/nerdr" && pwd -P)

# tmux lar socket-fila ligge igjen, og med nye navn hver gang ville de hopet seg opp.
rydd() {
  for server in "$MAAL" "$VERT" "$TOM"; do
    tmux -L "$server" kill-server 2>/dev/null
    rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$server"
  done
  rm -rf "$KONFIG"
}
trap rydd EXIT
trap 'exit 1' INT TERM

maal -f /dev/null new-session -d -s alfa -x 80 -y 20 -c "$MAPPE" "sh $FALSK"
maal new-session -d -s beta -x 80 -y 20 /bin/sh
maal new-session -d -s gamma -x 80 -y 20 /bin/cat
# Nye sesjoner får cat i stedet for et skall, så «claude» som skrives inn,
# bare blir stående.
maal set -g default-command /bin/cat
# Bindinger som i et tmux-oppsett. nerdr leser dem når den starter. r er
# «hent samtale» i nerdr, og den vinner.
maal bind-key '|' split-window -h \; bind-key T set -g @nerdr-binding ja \; \
  bind-key -r M run-shell "echo x >> $KONFIG/gjentatt" \; bind-key r source-file /dev/null \; \
  bind-key V run-shell "sleep 10" \; bind-key Q display-popup -E true
# Som vim-tmux-navigator, med en fil i stedet for vim.
maal bind-key -n C-l if-shell "test -e $KONFIG/vim" "send-keys C-l" "select-pane -R"

# alfa venter og gamma jobber. beta er et skall uten Claude og skal ikke vises.
# alfa registreres sist, så den står øverst.
registrer gamma gamma busy ",\"cwd\":\"$MAPPE\""
registrer alfa alfa waiting ",\"cwd\":\"$MAPPE\""
maal set -g @nerdr-utseende paner=bokser

# Fargene vertsserveren svarer nerdr med, så testen ser at panene får dem.
# `git` uten `~`: bash, som tmux kan starte kommandoen med, bytter ut `~`
# etter `=` med det ekte hjemmet før HOME er satt.
vert -f /dev/null start-server \; set -g window-style 'fg=#d0d1d2,bg=#0a0b0c' \; \
  new-session -d -s vert -x 110 -y 20 \
  "HOME=$KONFIG XDG_DATA_HOME=$KONFIG/data PATH=$KONFIG/bin:$PATH NERDR_MAPPER=git:$KONFIG/kode CLAUDE_CONFIG_DIR=$KONFIG $NERDR -L $MAAL; sleep 30"

sjekk "paner=bokser fra tmux gir bokser, med versjonen og hjelp øverst i agentlista" linje_har 1 '^ nerdr [0-9].* \? hjelp │╭─+╮$'
sjekk "så ny sesjon og sorteringen, høyrestilt" linje_har 2 '^ \+ ny sesjon +prioritert ││'
sjekk "og fanen som vises, med merket og × inne i den, og lukk nerdr til høyre" linje_har 2 '││ +● +[^ ]+ × +\+ +lukk nerdr │$'
sjekk "streken under toppen treffer streken under fanene, som er toppkanten på boksen" linje_har 3 '^─+┤├─+┤$'
sjekk "aktive står under streken, uten egen strek" linje_har 4 '^ aktive +│'
sjekk "alfa har ●, repoet og <1m i toppkanten" linje_har 5 '^╭─ ●  nerdr ─+ <1m ─╮'
beveg 10 6
sjekk "med musen over kortet står × i toppkanten i stedet for tiden" linje_har 5 '^╭─ ●  nerdr ─+  ×  ─╮'
beveg 60 8
sjekk "og tiden er tilbake når musen går" linje_har 5 '<1m ─╮'
sjekk "så oppgaven" linje_har 6 '^│ Fiks testene +│'
sjekk "og branchen" linje_har 7 '^│ main +│'
sjekk "gamma står under alfa, og uten oppgave er repoet tittelen" linje_har 10 '^│ nerdr +│'
sjekk "◐ til gamma er grønn" gronn_glyf 9
# Spør om bakgrunnen til den får svar, også i en sesjon nerdr ikke står i.
# refresh-client -r kom i tmux 3.5, og med eldre tmux svarer panene svart.
if tmux -V | awk '{ split($2, v, "."); exit !(v[1] > 3 || (v[1] == 3 && v[2] + 0 >= 5)) }'; then
  cat > "$KONFIG/bakgrunn.sh" << 'SLUTT'
stty -echo -icanon min 0 time 5
while :; do printf '\033]11;?\007'; cat -v; echo; done
SLUTT
  maal new-session -d -s farge "sh $KONFIG/bakgrunn.sh"
  sjekk "en pane får bakgrunnen til terminalen fra nerdr" i_pane farge 'rgb:0a0a/0b0b/0c0c'
  maal kill-session -t farge
fi
tast C-b u
sjekk "C-b u åpner innstillingene" har 'kortdesign +│ vanlig  minimal'
tast Down Down Right
sjekk "orden mappe gir navnet på repoet med strek på begge sider" linje_har 4 '^─ ▾  nerdr ─+'
sjekk "og bare branchen under oppgaven" linje_har 7 '^│ main +│'
tast Right
sjekk "orden aktivitet har ingen overskrifter" mangler '^ (aktive|ledige)'
tast Right Up Up Right Escape
sjekk "Esc lukker menyen" mangler 'kortdesign +│ vanlig'
sjekk "resten av testen bruker minimal" er 'paner=bokser plass=minimal orden=nerdr tittel=1 bredde=vanlig snarveier=av' maal show-options -gqv @nerdr-utseende
tast C-b u
sjekk "med minimal er oppgave borte fra innstillingene" mangler 'oppgave +│ 1'
klikk_paa 'vanlig  minimal'
sjekk "et klikk på vanlig viser oppgave under kortdesign" har '│ oppgave +│ 1  2  3'
klikk_paa 'minimal'
sjekk "og minimal tar den bort igjen" mangler 'oppgave +│ 1'
klikk 2 12
sjekk "et klikk utenfor lukker innstillingene" mangler 'innstillinger'

klikk "$(kolonne 2 'prioritert')" 2
sjekk "et klikk på sorteringen sorterer etter prosjekt" linje_har 4 '^─ ▾  nerdr ─+┤'
sjekk "og knappen sier det, høyrestilt" linje_har 2 ' prosjekt │'
klikk "$(kolonne 2 'prosjekt')" 2
sjekk "så etter aktivitet, uten overskrifter" linje_har 4 '^▎ ●  Fiks testene'
klikk "$(kolonne 2 'aktivitet')" 2
sjekk "og prioritert igjen" linje_har 4 '^ aktive +│'

sjekk "minimal har én linje: alfa under aktive med ●, oppgaven og <1m til høyre" linje_har 5 '^▎ ●  Fiks testene +<1m │'
sjekk "streken under toppen treffer skillelinja, der fanen som vises, er åpen" linje_har 3 '^─+┤├'
sjekk "gamma står under alfa med ◐, og uten oppgave er repoet tittelen" linje_har 6 '^  ◐  nerdr +<1m │'
sjekk "beta har ingen Claude og vises ikke" mangler beta
sjekk "alfa får størrelsen til boksen" er 70x16 dimensjon alfa

# Ramme står to over kortdesign, der innstillingene åpner.
tast C-b u Up Up Right Right Escape
sjekk "paner i et vindu har agentlista og panen i hver sin ramme, inntil hverandre" linje_har 1 '^╭─+╮╭─+╮$'
sjekk "med versjonen og hjelp inne i rammen" linje_har 2 '^│  nerdr [0-9].* \? hjelp ││'
sjekk "streken under fanene treffer kantene" linje_har 3 '│├─+┤$'
sjekk "streken under toppen går fra kant til kant" linje_har 4 '^├─+┤│'
sjekk "alfa med luft mot rammen" linje_har 6 '^│ ▎ ●  Fiks testene +<1m ││'
klikk "$(kolonne 3 'prioritert')" 3
sjekk "et klikk på sorteringen treffer inne i rammen" linje_har 3 'prosjekt │'
klikk "$(kolonne 3 'prosjekt')" 3
klikk "$(kolonne 3 'aktivitet')" 3
sjekk "og tilbake til prioritert" linje_har 3 'prioritert │'
klikk_paa 'hjelp'
sjekk "klikk på hjelp viser hjelpen" har 'trykk en tast for å lukke'
tast q
sjekk "og en tast lukker den" mangler 'trykk en tast for å lukke'
tast C-b u Up Up Right Escape
sjekk "og tilbake til bokser" linje_har 3 '^─+┤├'
sjekk "der alfa har samme størrelse som før" er 70x16 dimensjon alfa

tast Enter
tast -l 'hei æ'
tast Enter
sjekk "Enter går inn i alfa, og det du skriver, havner der" i_pane alfa 'hei æ'

vert set-buffer -b test "$(printf 'linje én\n$HOME "to"')"
vert paste-buffer -p -d -b test -t vert
sjekk "innliming starter med ^[[200~" i_pane alfa '^[[200~linje én'
sjekk "innliming slutter med ^[[201~, uten at tmux utvider \$HOME" i_pane alfa '$HOME "to"^[[201~'

hjul 64 40 4
sjekk "musehjulet kommer fram i alfa, regnet fra boksen" i_pane alfa '^[[<64;2;1M'

# Denne venter på intervallet, ikke på list_straks.
registrer alfa alfa idle ",\"cwd\":\"$MAPPE\""
sjekk "alfa blir ferdig mens du er inne, og er fortsatt aktiv, med ◆" linje_har 5 '^▎ ◆  Fiks testene'
registrer alfa alfa waiting ",\"cwd\":\"$MAPPE\""
list_straks

tast C-b w j
sjekk "j i agentlista bytter ikke, så alfa vises fortsatt" linje_har 5 '^▎ ●  Fiks testene'
sjekk "og gamma har ikke ▎" linje_har 6 '^  ◐  nerdr '
tast Escape
sjekk "Esc går tilbake til alfa" i_panen
tast C-b w j Enter
sjekk "j og Enter viser gamma" linje_har 6 '^▎ ◐  nerdr '
sjekk "og går inn i den" i_panen
sjekk "alfa venter igjen" linje_har 5 '^  ●  Fiks testene'

klikk 5 5
sjekk "klikk på alfa fra gamma går rett inn i alfa, og musen over alfa viser ×" linje_har 5 '^▎ .  Fiks testene +×  │'
sjekk "og du er i panen" i_panen
klikk 5 14
sjekk "klikk i agentlista utenfor kortene går ut" i_lista
klikk 60 8
sjekk "klikk i panen går inn" i_panen
sjekk "uten at klikket kommer fram i alfa" ikke_i_pane alfa '^[[<0;'
tast C-b w
sjekk "C-b w går tilbake til agentlista" i_lista

registrer gamma gamma idle
list_straks
sjekk "gamma blir ferdig og havner øverst under aktive med ◆, og uten cwd står gamma:0" linje_har 5 '^  ◆  gamma:0 +<1m │'
sjekk "alfa står rett under" linje_har 6 '^▎ ●  Fiks testene'

tast k Enter
sjekk "k og Enter går inn i gamma" i_panen
tast C-b w
sjekk "når du går ut, står gamma under ledige med ○" linje_har 9 '^▎ ○  gamma:0'
sjekk "streken over ledige går helt ut og treffer skillestreken" linje_har 7 '^─+┤'
sjekk "og ledige står under streken" linje_har 8 '^ ledige +│'
sjekk "nerdr har skrevet når du var inne i gamma, i @nerdr-sett" sett_er_tall gamma

tast Up
sjekk "↑ opp til alfa bytter ikke" linje_har 9 '^▎ ○  gamma:0'
tast Down q n
sjekk "q og n gjør ingenting i agentlista" linje_har 9 '^▎ ○  gamma:0'
klikk 5 9
sjekk "klikk på gamma går inn i den" i_panen
tast C-b w
sjekk "tilbake i agentlista" i_lista

sjekk "nederst i agentlista er det ingen knapper" linje_har 20 '^ +│'
# Snarveier står nederst i innstillingene.
tast C-b u Down Down Down Down Down Right Escape
sjekk "snarveiene nederst viser hent samtale med tasten" har 'hent samtale +C-b r'
klikk_paa 'handlinger'
sjekk "klikk på «handlinger» åpner handlingene" har 'del side om side'
tast Escape
sjekk "Esc lukker handlingene" mangler 'del side om side'
tast C-b u Down Down Down Down Down Left Escape
sjekk "og snarveiene kan slås av igjen" mangler 'hent samtale'
klikk_paa '? hjelp'
sjekk "klikk på «? hjelp» viser hjelpen" har 'trykk en tast for å lukke'
tast x
sjekk "en tast lukker hjelpen" mangler 'trykk en tast for å lukke'
tast C-b '?'
sjekk "C-b ? viser hjelpen med C-b f" har 'C-b f +ny sesjon'
tast x
sjekk "en tast lukker hjelpen igjen" mangler 'trykk en tast for å lukke'
tast C-b :
sjekk "C-b : fra lista åpner handlingene" har '⏎ kjør · klikk · esc lukk'
tast Escape
sjekk "Esc lukker dem" mangler '⏎ kjør'
tast C-b :
klikk 2 12
sjekk "et klikk utenfor lukker dem også" mangler '⏎ kjør'

klikk 3 2
sjekk "klikk på «+ ny sesjon» åpner popupen med en strek under søkefeltet" linje_har 4 '├─+┤'
sjekk "og uten treff" linje_har 5 '│ +│ +│$'
sjekk "og 6 mapper: de 2 du har brukt, og 4 under mappene, uten node_modules" linje_har 3 'mappe › +6 │'
tast -l an
sjekk "«an» treffer annet og de 2 under" linje_har 3 'mappe › an .*3/6'
sjekk "~/git/annet står først og er valgt" linje_har 5 '▎~/git/annet +│'
sjekk "og prosjektet i annet" linje_har 7 '~/git/annet/apps/web +│'
tast C-u
tast -l pny
sjekk "«pny» treffer bare prosjekt.ny" linje_har 3 'mappe › pny .*1/6'
sjekk "prosjekt.ny er valgt" linje_har 5 '▎~/git/prosjekt\.ny'

tast Enter
sjekk "Enter lager sesjonen prosjekt-ny i mappa" er "$(cd "$KONFIG/git/prosjekt.ny" && pwd -P)" mapper prosjekt-ny
sjekk "claude skrives inn i prosjekt-ny" i_pane prosjekt-ny claude
sjekk "og sesjonen er merket som nerdr sin" er 1 maal show-options -t prosjekt-ny -qv @nerdr-sesjon
sjekk "nerdr er inne i prosjekt.ny, øverst med ◌" linje_har 5 '^▎ ◌  prosjekt\.ny'
sjekk "og tastene går dit" i_panen

registrer ny prosjekt-ny idle ",\"cwd\":\"$KONFIG/git/prosjekt.ny\""
list_straks
sjekk "i registeret får prosjekt.ny vanlig merke, og er fortsatt aktiv" linje_har 5 '^▎ ○  prosjekt\.ny'

tast C-b f
sjekk "C-b f åpner popupen fra panen" har 'mappe ›'
tast -l pny
sjekk "«pny» igjen" linje_har 3 '1/6'
tast Enter
sjekk "samme mappe igjen gir sesjonen prosjekt-ny-2 i mappa" er "$(cd "$KONFIG/git/prosjekt.ny" && pwd -P)" mapper prosjekt-ny-2
sjekk "og prosjekt-ny har fortsatt ett vindu" linjer 1 maal list-windows -t prosjekt-ny
sjekk "nerdr er inne i den nye sesjonen" i_panen

tast C-b r
sjekk "C-b r viser samtalene" linje_har 2 'hent samtale'
sjekk "bare samtalen med meldinger, 1/1" linje_har 3 '1/1'
sjekk "annet  Fiks testene er valgt" linje_har 5 '▎annet  Fiks testene +<1m'
tast C-r
sjekk "C-r bytter til mappene" linje_har 2 'ny sesjon'
tast C-r
sjekk "C-r bytter tilbake" linje_har 2 'hent samtale'
tast Enter
sjekk "Enter lager sesjonen annet og skriver inn claude --resume abc-123" i_pane annet 'claude --resume abc-123'
sjekk "nerdr er inne i annet" i_panen

tast C-b f
sjekk "popupen åpner" har 'mappe ›'
tast Escape
sjekk "Esc lukker popupen" mangler 'mappe ›'
sjekk "Esc går tilbake til agentlista" i_lista
sjekk "Esc lager ingen ny sesjon" linjer 6 maal list-sessions

# De to som starter, står øverst blant de aktive, over alfa.
tast Up Up Up Up Up Up Up Up Down Down Enter
sjekk "↑ til toppen, ↓ ned til alfa og Enter viser den" linje_har 7 '^▎ ●  Fiks testene +<1m │'

tast C-b :
sjekk "C-b : åpner handlingene" har '⏎ kjør · klikk · esc lukk'
tast -l terminal
sjekk "søket står i feltet før det klikkes på treffet" har '› terminal'
klikk_paa 'ny terminal'
sjekk "«ny terminal» der gir en terminal i et nytt vindu i alfa" linjer 2 maal list-windows -t alfa
sjekk "i mappa til alfa" er "$MAPPE" mapper alfa:1
sjekk "og du er inne i den" i_panen
tast C-b '&'
sjekk "lukket igjen" linjer 1 maal list-windows -t alfa

tast C-b w
sjekk "+ står sist etter fanene, før lukk nerdr" linje_har 2 '×  \+ +lukk nerdr │$'
klikk "$(($(kolonne 2 '×  +') + 3))" 2
sjekk "klikk på + etter fanene gir en terminal i et nytt vindu" linjer 2 maal list-windows -t alfa
sjekk "i mappa til alfa" er "$MAPPE" mapper alfa:1
sjekk "slippet etter klikket kommer ikke fram i alfa" ikke_i_pane alfa '^[[<0;'
tast C-b '&'
sjekk "lukket igjen" linjer 1 maal list-windows -t alfa
tast C-b w
tast C-b
sjekk "C-b viser prefikstastene nederst i agentlista" linje_har 20 'C-b … f ny · w agentlista · \? mer'
sjekk "og toppen er den samme" linje_har 1 '^ nerdr [0-9].* \? hjelp │'

tast %
sjekk "% deler alfa" linjer 2 maal list-panes -t alfa:0
sjekk "to bokser som deler kanten, som går inn i streken under fanene" linje_har 3 '─┬─'
sjekk "begge panene står i nerdr-mappa" er "$MAPPE" mapper alfa:0
sjekk "tmux får plass til begge boksene" er 68x16 dimensjon alfa:0

tast Enter
tast -l 'til venstre'
sjekk "Enter går inn i Claude-en og ikke i den nye panen" i_pane alfa:0.0 'til venstre'
klikk 90 5
sjekk "klikk i høyre pane gjør den aktiv" er 1 pane_indeks
tast -l 'til høyre'
sjekk "det du skriver, havner i høyre pane" i_pane alfa:0.1 'til høyre'

for i in $(seq 1 30); do maal send-keys -t alfa:0.1 "linje $i" Enter; done
# cat ekkoer hver linje, og telleren er bare stabil når alt er kommet fram.
sjekk "bunnen av høyre boks viser linje 30, to ganger" er 2 tell 'linje 30'
for i in 1 2 3 4; do hjul 64 90 6; done
sjekk "fire hakk opp gir 12/… på toppen av rammen" linje_har 3 ' 12/[0-9]+ '
for i in 1 2; do hjul 65 90 6; done
sjekk "to hakk ned gir 6/…" linje_har 3 ' 6/[0-9]+ '
tast Enter
sjekk "Enter går tilbake til bunnen uten teller" linje_mangler 3 '[0-9]+/[0-9]+'
dra 85 4 100 6
sjekk "å dra i en pane uten mus kopierer linjene" grep -q '^linje [0-9]*$' "$KONFIG/kopiert"
sjekk "kopiert står på rammen" linje_har 3 ' kopiert '

maal send-keys -t alfa:0.1 'kopier meg' Enter
sjekk "cat ekkoer linja, så den står to ganger" er 2 tell 'kopier meg'
tast C-b '['
sjekk "C-b [ starter kopimodus, og det står på rammen" linje_har 3 ' kopi '
sjekk "hintet står nederst" har 'v marker · y kopier · q ut'
tast k w v e y
sjekk "k w v e y kopierer det siste ordet på linja over" er meg cat "$KONFIG/kopiert"
sjekk "y går ut av kopimodus" mangler 'v marker'
tast C-b '[' k V k y
sjekk "V og k kopierer begge linjene" er 2 grep -c '^kopier meg$' "$KONFIG/kopiert"
tast C-b '[' g g
sjekk "gg ruller til toppen av historikken" linje_har 3 ' kopi [0-9]+/[0-9]+ '
tast q
sjekk "q går ut og tilbake til bunnen" linje_mangler 3 'kopi|[0-9]+/[0-9]+'

tast C-b C-b
sjekk "C-b C-b sender ^B til panen" i_pane alfa:0.1 '^B'
tast C-b o
sjekk "C-b o gjør Claude-en aktiv igjen" er 0 pane_indeks

tast C-l
sjekk "C-l fra bind -n bytter pane når sjekken i if-shell slår feil" er 1 pane_indeks
touch "$KONFIG/vim"
tast C-l
sjekk "og sendes til panen når den slår til" i_pane alfa:0.1 '^L'
rm "$KONFIG/vim"
tast C-b o
sjekk "C-b o tilbake til Claude-en" er 0 pane_indeks

tast C-b z
sjekk "C-b z zoomer inn" er 1 zoom
sjekk "med zoom vises bare én boks" mangler '┴'
sjekk "fanen viser zoomen" har ' Z ×'
tast C-b z
sjekk "C-b z igjen zoomer ut" er 0 zoom
sjekk "begge boksene er tilbake" har '╰─+┴─+╯'
sjekk "uten zoom står det ikke på fanen" mangler ' Z ×'

tast C-b :
sjekk "C-b : fra panen åpner handlingene" har '⏎ kjør · klikk · esc lukk'
tast -l zoom
sjekk "«zoom» viser kommandoen med tasten" har 'zoom pane +C-b z'
tast Enter
sjekk "Enter kjører den" er 1 zoom
tast C-b :
sjekk "C-b : fra panen igjen åpner dem" har '⏎ kjør · klikk · esc lukk'
tast -l zoom
tast Enter
sjekk "og zoom igjen zoomer ut" er 0 zoom

# tmux 3.4 kjører window-resized også når størrelsen blir den samme, så hver
# linje fra hooken sammenlignes med størrelsen vinduet hadde før.
maal list-windows -a -F '#{window_id} #{window_width}x#{window_height}' > "$KONFIG/for"
maal set-hook -g window-resized "run-shell 'echo #{window_id} #{window_width}x#{window_height} >> $KONFIG/storrelser'"
tast C-b ')'
sjekk "C-b ) går til neste Claude" linje_mangler 7 '^▎'
tast C-b '('
sjekk "C-b ( går tilbake til alfa" linje_har 7 '^▎ ●  Fiks testene +<1m │'
# Et vindu som endrer størrelse, gjør det like etter byttet.
sleep 0.5
sjekk "ingen vindu endrer størrelse når du bytter Claude" samme_storrelser
maal set-hook -gu window-resized

tast C-b o C-b x
sjekk "C-b x lukker panen uten å spørre" linjer 1 maal list-panes -t alfa:0

tast C-b '"'
sjekk "C-b \" deler over og under" linjer 2 maal list-panes -t alfa:0
# Rad 3 er streken under fanene, med de samme tegnene.
sjekk "og nerdr viser streken mellom dem" under_toppen_har '├─+┤$'
tast C-b x
sjekk "C-b x lukker den nye" linjer 1 maal list-panes -t alfa:0
# Før nerdr har listet panene på nytt, så x må gå til den tmux har gjort aktiv.
tast C-b '"' C-b x
sleep 0.5
sjekk "C-b x rett etter en split lukker den nye" linjer 1 maal list-panes -t alfa:0
sjekk "og Claude-en står igjen" i_pane alfa:0 'Do you want to proceed?'
sjekk "uten split fyller Claude-en hele visningen igjen" er 70x16 dimensjon alfa:0

tast C-b '|'
sjekk "C-b | fra tmux-oppsettet deler side om side" side_om_side
tast C-b x
sjekk "og C-b x lukker den" linjer 1 maal list-panes -t alfa:0
tast C-b T
sjekk "C-b T sender set-option til tmux" er ja maal show-options -gqv @nerdr-binding
tast C-b M M
sjekk "M med -r gjentas uten prefikset" linjer 2 cat "$KONFIG/gjentatt"
tast C-b V
tast -l "etter V"
sjekk "en binding som venter, som run-shell med en popup, stopper ikke panen" har "etter V"
tast C-b Q
sjekk "en popup nerdr ikke kan vise, gir en beskjed i stedet for ingenting" har "C-b Q åpner en popup i tmux"
# Svarer ikke tilkoblingen, kobler nerdr til på nytt. Lista hentes hvert annet
# sekund, og etter fem sekunder uten svar gir nerdr opp tilkoblingen.
kill -STOP "$(pgrep -f -- "-L $MAAL -C attach-session")"
sleep 7
tast -l " etter frys"
sjekk "panen kommer tilbake når tmux slutter å svare" har "etter frys"
tast C-b w

# Ramme står over bredde, som står over kortdesign, der menyen åpner.
tast C-b u Up Up Right Escape
sjekk "linjer rundt panene i menyen gjør alfa større" er 74x18 dimensjon alfa
sjekk "med linjer er det ingen bokser" mangler '╰'
tast C-b u Up Up Left Escape
sjekk "og bokser igjen" er 70x16 dimensjon alfa
sjekk "boksen er tilbake" har '╰'

tast C-b c
sjekk "C-b c fra agentlista lager alfa:1" linjer 2 maal list-windows -t alfa
sjekk "to faner øverst, og terminalen har nummeret på vinduet" linje_har 2 '││ +\S+ +[^ ]+ +(× +)?1 [^ ]+ +(× +)?\+'
sjekk "nerdr er inne i det nye vinduet" i_panen
tast -l 'i vindu 1'
sjekk "det du skriver, havner i alfa:1" i_pane alfa:1 'i vindu 1'

tast C-b n
sjekk "C-b n går rundt til 0" er 0 vindu_indeks
tast C-b l
sjekk "C-b l går tilbake til 1" er 1 vindu_indeks
tast C-b 0
sjekk "C-b 0 går til 0" er 0 vindu_indeks
klikk "$(fane_to navn)" 2
sjekk "klikk på fane 1 viser vindu 1" er 1 vindu_indeks
klikk "$(fane_to kryss)" 2
sjekk "klikk på × på fanen lukker vinduet uten å spørre" linjer 1 maal list-windows -t alfa
sjekk "bare én fane står igjen" linje_har 2 '││ +\S+ +[^ ]+ × +\+ +lukk nerdr │$'
tast C-b w Enter
sjekk "C-b w og Enter går inn i Claude-en i vindu 0" er 0 vindu_indeks

tast C-b c
sjekk "C-b c lager alfa:1 igjen" linjer 2 maal list-windows -t alfa
tast C-b '&'
sjekk "C-b & lukker vinduet uten å spørre" linjer 1 maal list-windows -t alfa
tast C-b w

tast C-b w Up Up Up Up Up Up Up Up
for i in $(seq 1 14); do
  maal new-session -d -s "ekstra$i" -x 80 -y 20 -c "$MAPPE"
  registrer "ekstra$i" "ekstra$i" idle ",\"cwd\":\"$MAPPE\""
done
list_straks
sjekk "får ikke agentlista plass, har nederste rad en pil" linje_har 20 '^  ↓ +│'
sjekk "og den starter med luft under streken" linje_har 5 '^ aktive'
sjekk "under streken er det ingen pil" linje_mangler 4 '↑'
for i in 1 2 3 4; do hjul 65 5 8; done
sjekk "hjulet ruller agentlista, og under streken er det en pil" linje_har 4 '^  ↑ '
sjekk "som er oransje fordi alfa over spør" linje_med_farger_har 4 '38;2;217;119;87m ↑'
for i in $(seq 1 20); do tast Down; done
tast Enter
sjekk "den valgte nederst i agentlista vises" har '^▎ ○'
tast C-b w
sjekk "nederst er det ingen pil" linje_mangler 20 '↓'
klikk 3 4
sjekk "klikk på pilen ruller en side opp" linje_har 20 '↓'
for i in $(seq 1 14); do
  maal kill-session -t "ekstra$i"
  rm "$KONFIG/sessions/ekstra$i.json"
done
list_straks
sjekk "nerdr kobler til igjen når sesjonen den viste, forsvinner" er 1 klienter
sjekk "når alt får plass igjen, er pilene borte" mangler ' [↑↓] '
tast Up Up Up Up Up Up Up Up Down Down Enter C-b w

maal new-session -d -s lukk -x 80 -y 20 -c "$MAPPE"
maal select-pane -t lukk -T '✳ Lukk meg'
registrer lukk lukk idle ",\"cwd\":\"$MAPPE\""
maal split-window -d -t lukk:0 -c "$MAPPE"
maal select-pane -t lukk:0.1 -T '✳ Lukk nummer to'
registrer lukk2 lukk:0.1 idle ",\"cwd\":\"$MAPPE\""
list_straks
sjekk "to Claude-er i samme vindu" har 'Lukk nummer to'
rad=$(linja_med 'Lukk meg')
sjekk "uten musen over kortet er det ingen ×" linje_mangler "$rad" '×'
beveg 10 "$rad"
sjekk "med musen over kortet står × der tiden var" linje_har "$rad" 'Lukk meg +×  │'
klikk 34 "$rad"
sjekk "klikk ved siden av × spør" har 'lukke sesjonen\? '
sjekk "om bare Claude-en, når en til står i vinduet" har '«Lukk meg»\. De andre Claude-ene i vinduet'
tast n
sjekk "n lukker popupen" mangler 'lukke sesjonen'
sjekk "og lar Claude-en stå" har 'Lukk meg'
klikk 33 "$rad"
sjekk "et klikk til spør igjen" har ' avbryt '
svar=$(linja_med ' avbryt ')
klikk "$(kolonne "$svar" ' avbryt ')" "$svar"
sjekk "klikk på «avbryt» lukker popupen" mangler 'lukke sesjonen'
sjekk "og lar panen stå" linjer 2 maal list-panes -t =lukk:0
klikk 33 "$rad"
sjekk "og en gang til" har ' avbryt '
klikk "$(kolonne "$svar" ' lukk ')" "$svar"
sjekk "klikk på «lukk» lukker bare panen" linjer 1 maal list-panes -t =lukk:0
sjekk "og kortet er borte" mangler 'Lukk meg'
rm "$KONFIG/sessions/lukk.json"
rad=$(linja_med 'Lukk nummer to')
beveg 10 "$rad"
klikk 33 "$rad"
sjekk "alene i vinduet spør den om vinduet" har '«Lukk nummer to» og vinduet den står i\.'
tast y
sjekk "y lukker vinduet, og sesjonen med det" uten_sesjon lukk
rm "$KONFIG/sessions/lukk2.json"

# En sesjon nerdr har laget, hører til Claude-en i den.
maal new-session -d -s egen -x 80 -y 20 -c "$MAPPE"
maal set-option -t egen @nerdr-sesjon 1
maal select-pane -t egen -T '✳ Egen sesjon'
registrer egen egen idle ",\"cwd\":\"$MAPPE\""
maal new-window -d -t egen:
list_straks
sjekk "Claude-en i en sesjon nerdr har laget, står i agentlista" har 'Egen sesjon'
rad=$(linja_med 'Egen sesjon')
beveg 10 "$rad"
klikk 33 "$rad"
sjekk "× spør om hele sesjonen, med det som kjører i den" har 'sesjonen egen, der cat i'
tast y
sjekk "y lukker sesjonen" uten_sesjon egen
rm "$KONFIG/sessions/egen.json"

dra 36 8 46 8
sjekk "å dra i streken gjør agentlista bredere" linje_har 7 '^▎ ●  Fiks testene +<1m +││'
sjekk "og alfa smalere" er 60x16 dimensjon alfa
sjekk "bredden står i tmux" er 46 maal show-options -gqv @nerdr-liste
klikk 46 8
klikk 46 8
sjekk "dobbeltklikk på streken gjør agentlista til en stripe" linje_har 7 '^▎● ││'
sjekk "med bare tegnene" mangler 'Fiks testene'
sjekk "også i tmux" er '46 stripe' maal show-options -gqv @nerdr-liste
klikk 4 8
klikk 4 8
sjekk "dobbeltklikk igjen gir bredden tilbake" er 60x16 dimensjon alfa
tast C-b b
sjekk "C-b b gjør også agentlista til en stripe" linje_har 7 '^▎● ││'
tast C-b b
sjekk "og C-b b igjen gir bredden tilbake" er 60x16 dimensjon alfa
dra 46 8 2 8
sjekk "å dra streken helt inn gir stripa" linje_har 7 '^▎● ││'
tast C-b
sjekk "fra stripa står hintet over panen" linje_har 20 '^ C-b … f ny · w agentlista · \? mer'
tast w
dra 4 8 36 8
sjekk "og å dra den ut gir agentlista tilbake" er 70x16 dimensjon alfa

# Med flere nerdr-er koblet til, er det den du ser på, som bestemmer størrelsen.
tast -l "$(printf '\033[O')"
sjekk "uten fokus teller ikke størrelsen til nerdr" uten_storrelse
tast -l "$(printf '\033[I')"
sjekk "med fokus teller den igjen" med_storrelse
sjekk "og vinduet har fortsatt størrelsen til nerdr" er 70x16 dimensjon alfa

tast C-b F
sjekk "C-b F starter en chat uten velgeren" i_pane chat claude
sjekk "i en mappe for chat, som lages" er "$(cd "$KONFIG/data/nerdr/chat" && pwd -P)" mapper chat

klikk_paa 'lukk nerdr'
sjekk "klikk på «lukk nerdr» avslutter" uten_klienter

sjekk "nerdr liste grupperer som TUI-et: alfa er aktiv, og gamma og prosjekt.ny er ledige, nyest først" \
  er 'AKTIVE: ● nerdr, LEDIGE: ○ prosjekt.ny, ○ gamma:0, ' gruppert
sjekk "nerdr liste --json har tilstanden fra Claude" er 'venter klar klar ' fra_json tilstand
sjekk "nerdr liste --json har merket" er 'spør sett sett ' fra_json merke
sjekk "nerdr liste --json har gruppen" er 'venter ferdig ferdig ' fra_json gruppe
sjekk "nerdr liste --json har repoet der det er et" er 'nerdr ' fra_json repo
sjekk "nerdr liste --json har versjon" inneholder "$(nerdr -L "$MAAL" liste --json)" '"versjon":1'
sjekk "alle tre har sett med et tall" er 3 sett_i_json
sjekk "nerdr samtaler viser Fiks testene i annet, med id" inneholder "$(nerdr samtaler)" 'abc-123  annet  Fiks testene'

# Et skall som ikke leser oppstartsfilene til brukeren, der en ekte claude
# kan stå først i PATH og ville sendt prompten.
printf '#!/bin/sh\nprintf "argument: %%s\\n" "$@"\n' > "$KONFIG/bin/claude"
chmod +x "$KONFIG/bin/claude"
maal set-option -g default-command "PATH='$KONFIG/bin:/usr/bin:/bin' ENV= exec /bin/sh"

ut=$(nerdr -L "$MAAL" ny "$KONFIG/kode/tredje")
sjekk "nerdr ny lager sesjonen tredje" inneholder "$ut" 'tmux-sesjonen tredje'
sjekk "og skriver inn claude" i_pane tredje claude
sjekk "og merker sesjonen" er 1 maal show-options -t tredje -qv @nerdr-sesjon
ut=$(nerdr -L "$MAAL" ny --fortsett abc-123 --json)
sjekk "nerdr ny --fortsett finner mappa annet, og lager annet-2 når annet finnes" inneholder "$ut" '"sesjon":"annet-2"'
sjekk "med claude --resume" i_pane annet-2 'claude --resume abc-123'
ut=$(nerdr -L "$MAAL" ny "$KONFIG/kode/tredje" --json --navn 'ticket 11' -- "it's" '$HOME')
sjekk "nerdr ny --navn har navnet i JSON" inneholder "$ut" '"navn":"ticket 11"'
sjekk "og claude får navnet med -n" i_pane tredje-2 'argument: ticket 11'
sjekk "og prompten etter -- som ett argument, uten at skallet tolker den" i_pane tredje-2 "argument: it's \$HOME"
ut=$(nerdr -L "$MAAL" ny --chat --json)
sjekk "nerdr ny --chat bruker samme mappe som C-b F, og lager chat-2" inneholder "$ut" '"sesjon":"chat-2"'
sjekk "--chat sammen med en mappe gir bruken" inneholder "$(nerdr -L "$MAAL" ny "$KONFIG/kode/tredje" --chat)" 'bruk: nerdr'

registrer tredje tredje busy ',"sessionId":"abc-123"'
sjekk "en samtale som kjører, startes ikke en gang til" inneholder "$(nerdr -L "$MAAL" ny --fortsett abc-123)" 'samtalen abc-123 kjører alt'
sjekk "ukjent id gir feil" inneholder "$(nerdr -L "$MAAL" ny --fortsett finnes-ikke)" 'fant ingen samtale med id finnes-ikke'
sjekk "en id som ikke er bokstaver, tall og -, skrives ikke inn i skallet" \
  inneholder "$(nerdr -L "$MAAL" ny "$KONFIG/kode/tredje" --fortsett 'abc; ls')" 'er ikke en id for en samtale'
maal kill-server

# Den nye serveren gir panene de samme id-ene, så Claude-ene fra før ville
# stått i lista. Igjen er bare en Claude i en vanlig terminal, med testen som
# prosessen.
rm "$KONFIG"/sessions/*.json
printf '{"kind":"interactive","status":"idle"}' > "$KONFIG/sessions/$$.json"
vert new-session -d -s tom "NERDR_PREFIKS=C-a CLAUDE_CONFIG_DIR=$KONFIG $NERDR -L $TOM; sleep 30"
sjekk "uten tmux-server lager nerdr en sesjon" linjer 1 tmux -L "$TOM" list-sessions
sjekk "uten Claude forklarer nerdr hva lista er" vert_har tom 'Her er det tomt foreløpig'
sjekk "og at én Claude kjører utenfor tmux" vert_har tom 'Du har én Claude åpen i en vanlig'
vert send-keys -t tom C-a
sjekk "NERDR_PREFIKS gir et annet prefiks, og hintet viser det" vert_har tom 'C-a … f ny · w agentlista'
vert send-keys -t tom w q C-a d
sjekk "q gjør ingenting, og C-a d avslutter" uten_klienter "$TOM"

vert new-session -d -s inne -x 120 "$NERDR -L $VERT; echo slutt \$?; CLAUDE_CONFIG_DIR=$KONFIG $NERDR -L $VERT liste --json; sleep 30"
sjekk "inne i serveren den skal vise, sier nerdr fra og avslutter" vert_har inne 'du er allerede inne i nerdr\.'
sjekk "med 1" vert_har inne '^slutt 1'
sjekk "men nerdr liste virker der" vert_har inne '"versjon":1'
sjekk "uten tmux sier nerdr fra" inneholder "$(PATH=/finnes-ikke "$NERDR" 2>&1)" 'fant ikke tmux'

echo "$antall sjekker, alle grønne"
