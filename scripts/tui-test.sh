#!/bin/sh
# Kjører nerdr inne i en tmux-server og lar den vise en isolert nerdr-core,
# med falske Claude-er. Ingenting av det er brukerens eget: kjernen har sin
# egen sesjon, socket og tilstand, og stoppes på PID-en scriptet startet. Bygg
# med `cargo build` først. Kjernen er `$NERDR_CORE`, ellers bygges den i
# `target/kjerne`. Stopper ved første sjekk som feiler, skriver den ut med
# skjermen til nerdr og går ut med 1. Sjekkene bygger på hverandre, så de etter
# en feil sier lite.
# Startes testen fra en terminal i nerdr, ville TUI-et i verten tro det var inne
# i nerdr og avslutte, eller koble seg til brukerens kjerne.
unset NERDR_CORE_TERMINAL NERDR_CORE_SOCKET
HER=$(cd "$(dirname "$0")" && pwd)
ROT=$(cd "$HER/.." && pwd -P)
NERDR=$ROT/target/debug/nerdr
FALSK=$HER/falsk-claude.sh
KONFIG=$(mktemp -d)
# Kort, så socketene holder seg under grensen på 104 byte.
KJ=/tmp/nk-$$
# En egen vert for hver kjøring, så to kjøringer samtidig, som fra to
# worktrees, ikke dreper hverandres.
VERT=nerdr-vert-$$
antall=0
kjerner=

if [ -z "$NERDR_CORE" ]; then
  cargo build --quiet -p nerdr-core --manifest-path "$ROT/Cargo.toml" --target-dir "$ROT/target/kjerne" || exit 1
  NERDR_CORE=$ROT/target/kjerne/debug/nerdr-core
fi

# start_kjerne <navn>: en kjerne med socketen $KJ/<navn>.sock.
start_kjerne() {
  mkdir -p "$KJ/$1"
  NERDR_CORE_SESSION=nerdr-tui-$$-$1 NERDR_CORE_SOCKET="$KJ/$1.sock" XDG_STATE_HOME="$KJ/$1" \
    "$NERDR_CORE" server < /dev/null > /dev/null 2> "$KJ/$1/feil" &
  kjerner="$kjerner $!"
  i=0
  until [ -S "$KJ/$1.sock" ]; do
    i=$((i + 1))
    [ $i -lt 100 ] || { echo "kjernen $1 startet ikke:"; cat "$KJ/$1/feil"; exit 1; }
    sleep 0.05
  done
}
kjerne() { NERDR_CORE_SOCKET=$KJ/maal.sock "$NERDR_CORE" "$@"; }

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
# Kortet du går ut av, holder plassen i to sekunder, så det må være lenger enn det.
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
      vert capture-pane -p -t "${skjerm_til:-vert}" | sed 's/^/  │/'
      # På CI er maskinen ikke for hånden, så mappene nerdr så, skrives ut.
      if [ -n "${CI:-}" ]; then
        echo "  KONFIG=$KONFIG TMPDIR=${TMPDIR:-}"
        find "$KONFIG" -maxdepth 6 -type d ! -path "$KONFIG/data*" | sort | sed "s|^$KONFIG|  ~|"
      fi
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
mangler() { ! har "$1"; }
# Det som står i terminalen med id-en, slik kjernen har den.
i_pane() { kjerne read "$1" | grep -qF -- "$2"; }
# Kolonnen, fra 1, til navnet i fane nummer to, eller til × etter det, som står
# der også når den ikke vises. Navnene endrer seg med programmet som kjører, så
# de kan ikke letes fram. Foran fanene står navnet på sesjonen.
fane_to() {
  skjerm | sed -n 2p | perl -CSA -Mutf8 -ne 'BEGIN { $hva = shift } /││ +\S+ +\S+ +[^ ]+ +(?:× +)?(\S+ [^ ]+)/ and print $hva eq "navn" ? $-[1] + 1 : $+[1] + 2' "$1"
}
# Kolonnen, fra 1, der teksten starter på linja, regnet i tegn.
kolonne() { skjerm | sed -n "$1p" | perl -CSA -e '$s = shift; while (<STDIN>) { print index($_, $s) + 1 }' "$2"; }
er() {
  forventet=$1
  shift
  [ "$("$@")" = "$forventet" ]
}
inneholder() { case $1 in *"$2"*) ;; *) return 1 ;; esac; }
tell() { skjerm | grep -o -- "$1" | wc -l | tr -d ' '; }
# Linja, fra 1, der teksten står første gang.
rad_med() { skjerm | grep -n -- "$1" | head -1 | cut -d: -f1; }
# klikk_paa <tekst>, midt i teksten der den står første gang.
klikk_paa() {
  rad=$(rad_med "$1")
  klikk "$(($(kolonne "$rad" "$1") + 1))" "$rad"
}
# Tastene går til lista når nerdr ikke viser markøren til panen.
i_lista() { er 0 vert display-message -p -t vert '#{cursor_flag}'; }
i_panen() { er 1 vert display-message -p -t vert '#{cursor_flag}'; }
# Verdien til en linje i innstillingsfila.
innstilling() { grep "^$1=" "$KONFIG/data/nerdr/innstillinger" | cut -d= -f2-; }

# Det kjernen har om terminalene, fra `ls --json`: id-en, navnet på sesjonen,
# mappa, etiketten nerdr.sett og id-en til sesjonen.
terminaler() {
  kjerne ls --json | perl -MJSON::PP -e 'local $/; my $l = decode_json(<STDIN>);
    my %navn = map { $_->{id} => $_->{name} } @{$l->{sessions}};
    binmode STDOUT, ":utf8";
    for my $t (@{$l->{terminals}}) {
      print "$t->{id}\t$navn{$t->{session}}\t$t->{cwd}\t", ($t->{labels}{"nerdr.sett"} // ""), "\t$t->{session}\n";
    }'
}
# Kolonner og rader til terminalen, som kjernen har dem.
storrelse() {
  kjerne ls --json | perl -MJSON::PP -e 'local $/; my $l = decode_json(<STDIN>);
    for my $t (@{$l->{terminals}}) { print "$t->{cols}x$t->{rows}\n" if $t->{id} eq $ARGV[0] }' "$1"
}
# Id-en til terminalen med sesjonen.
id_for() { terminaler | awk -F '\t' -v s="$1" '$2 == s { print $1; exit }'; }
# Slår opp i hvert forsøk, siden terminalen og mappa kan komme etter at sjekken starter.
sesjon_har() { i_pane "$(id_for "$1")" "$2"; }
chat_i_mappa() { er "$(cd "$KONFIG/data/nerdr/chat" && pwd -P)" mappe_til chat; }
mappe_til() { terminaler | awk -F '\t' -v s="$1" '$2 == s { print $3; exit }'; }
sett_er_tall() { terminaler | awk -F '\t' -v id="$1" '$1 == id { print $4 }' | grep -Eq '^[0-9]+$'; }
# Antall terminaler i sesjonen, og mappa til den siste av dem.
antall_i_sesjon() { terminaler | awk -F '\t' -v s="$1" '$2 == s' | wc -l | tr -d ' '; }
mappe_til_siste() { terminaler | awk -F '\t' -v s="$1" '$2 == s { m = $3 } END { print m }'; }
antall_terminaler() { terminaler | wc -l | tr -d ' '; }
sesjon_til() { terminaler | awk -F '\t' -v id="$1" '$1 == id { print $5 }'; }
uten_terminal() { ! terminaler | cut -f1 | grep -qx -- "$1"; }

# start_falsk <mappe> [argumenter til falsk-claude.sh]: id-en til terminalen.
start_falsk() {
  mappe=$1
  shift
  (cd "$mappe" && kjerne start --json -- sh "$FALSK" "$@") | grep -o '"id":"t[0-9]*"' | cut -d'"' -f4
}
# status <id> <idle|working|blocked|done>
status() { kjerne send "$1" "status:$2" --enter > /dev/null; }

# Først i PATH for nerdr, så det testen kopierer, ikke havner på utklippstavla.
mkdir "$KONFIG/bin" "$KONFIG/sessions"
printf '#!/bin/sh\ncat > "%s/kopiert"\n' "$KONFIG" > "$KONFIG/bin/pbcopy"
chmod +x "$KONFIG/bin/pbcopy"
# Skallet nerdr starter Claude med: `$SHELL -l -i -c 'claude "$@"' claude
# <argumenter>`. Det skriver ut kommandoen og kjører den falske Claude uten
# tittel, så ingen oppstartsfil eller ekte `claude` kommer med. Et vanlig skall får
# færre argumenter, og dash på Linux avslutter ved en shift forbi dem.
printf '#!/bin/sh\n[ $# -lt 5 ] || shift 5\nprintf "claude %%s\\nmiljø %%s\\n" "$*" "$NERDR_TEST"\nexec /bin/sh %s tittel= "$@"\n' "$FALSK" > "$KONFIG/bin/skall"
chmod +x "$KONFIG/bin/skall"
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
mkdir -p "$KONFIG/data/nerdr"
echo utseende=paner=bokser > "$KONFIG/data/nerdr/innstillinger"

# tmux lar socket-fila ligge igjen, og med nye navn hver gang ville de hopet seg opp.
rydd() {
  vert kill-server 2> /dev/null
  rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$VERT"
  for pid in $kjerner; do
    kill "$pid" 2> /dev/null
  done
  wait 2> /dev/null
  rm -rf "$KONFIG" "$KJ"
}
trap rydd EXIT
trap 'exit 1' INT TERM

mkdir -m 700 "$KJ"
start_kjerne maal
# gamma jobber, beta er et skall uten Claude og skal ikke vises, og alfa spør.
# alfa melder sist, så den står øverst.
GAMMA=$(start_falsk "$MAPPE" status=working tittel=)
BETA=$(cd "$MAPPE" && kjerne start --json -- /bin/cat | grep -o '"id":"t[0-9]*"' | cut -d'"' -f4)
ALFA=$(start_falsk "$MAPPE" status=blocked)
kjerne label "$ALFA" nerdr.startet=1 > /dev/null
ALFA_SESJON=$(sesjon_til "$ALFA")
# Kjernen kaller sesjonene etter mappa, og alfa er den tredje.
ALFA_NAVN=nerdr-3

# Fargene vertsserveren svarer nerdr med, så testen ser at terminalene får dem.
# NERDR_TEST har bare nerdr, ikke kjernen.
# `git` uten `~`: bash, som tmux kan starte kommandoen med, bytter ut `~`
# etter `=` med det ekte hjemmet før HOME er satt.
MILJO="NERDR_TEST=fra-nerdr HOME=$KONFIG XDG_DATA_HOME=$KONFIG/data PATH=$KONFIG/bin:$PATH SHELL=$KONFIG/bin/skall NERDR_MAPPER=git:$KONFIG/kode CLAUDE_CONFIG_DIR=$KONFIG NERDR_CORE=$NERDR_CORE NERDR_CORE_SOCKET=$KJ/maal.sock"
vert -f /dev/null start-server \; set -g window-style 'fg=#d0d1d2,bg=#0a0b0c' \; \
  new-session -d -s vert -x 110 -y 20 "env $MILJO $NERDR --tui; echo nerdr avsluttet \$?; sleep 30"

sjekk "paner=bokser fra fila gir bokser, med versjonen og hjelp øverst i agentlista" linje_har 1 '^ nerdr [0-9].* \? hjelp │╭─+╮$'
sjekk "så ny sesjon og sorteringen, høyrestilt" linje_har 2 '^ \+ ny sesjon +prioritert ││'
sjekk "og navnet på sesjonen og fanen som vises, med merket og × inne i den, og lukk nerdr til høyre" linje_har 2 '││ +nerdr-3 +● +[^ ]+ × +\+ +lukk nerdr │$'
sjekk "streken under toppen treffer streken under fanene, som er toppkanten på boksen" linje_har 3 '^─+┤├─+┤$'
sjekk "aktive står under streken, uten egen strek" linje_har 4 '^ aktive +│'
sjekk "alfa har ●, repoet og <1m i toppkanten" linje_har 5 '^╭─ ●  nerdr ─+ <1m ─╮'
beveg 10 6
sjekk "med musen over kortet står × i toppkanten i stedet for tiden" linje_har 5 '^╭─ ●  nerdr ─+  ×  ─╮'
beveg 60 8
sjekk "og tiden er tilbake når musen går" linje_har 5 '<1m ─╮'
sjekk "så oppgaven" linje_har 6 '^│ Fiks testene +│'
kjerne label "$ALFA" nerdr.navngitt=1 > /dev/null
kjerne rename "$ALFA" "Ny oppgave" > /dev/null
sjekk "et navn noen ga sesjonen, går foran oppgaven" linje_har 6 '^│ Ny oppgave +│'
kjerne label "$ALFA" --remove nerdr.navngitt > /dev/null
sjekk "og navnet kjernen ga, gjør det ikke" linje_har 6 '^│ Fiks testene +│'
kjerne rename "$ALFA" "$ALFA_NAVN" > /dev/null
sjekk "og branchen" linje_har 7 '^│ main +│'
sjekk "gamma står under alfa, og uten oppgave er sesjonen tittelen" linje_har 10 '^│ nerdr +│'
sjekk "◐ til gamma er grønn" gronn_glyf 9
sjekk "alfa vises til høyre med fargene og dialogen fra kjernen" har 'Do you want to proceed\?'
sjekk "og den røde teksten har fargen sin" linje_med_farger_har 4 '38;2;217;119;87m● Claude'
sjekk "og fet tekst og grønn bakgrunn" linje_med_farger_har 4 '1mfet'
sjekk "bredden på tegnene fra kjernen holder, så teksten etter et bredt tegn står der den skal" har '漢字 x'
sjekk "alfa får størrelsen til boksen" er 70x16 storrelse "$ALFA"
# Spør om bakgrunnen til den får svar, også en terminal nerdr ikke viser.
cat > "$KONFIG/bakgrunn.sh" << 'SLUTT'
stty -echo -icanon min 0 time 5
while :; do printf '\033]11;?\007'; cat -v; echo; done
SLUTT
FARGE=$(cd "$MAPPE" && kjerne start --json -- sh "$KONFIG/bakgrunn.sh" | grep -o '"id":"t[0-9]*"' | cut -d'"' -f4)
sjekk "en terminal får bakgrunnen til terminalen fra nerdr" i_pane "$FARGE" 'rgb:0a0a/0b0b/0c0c'
kjerne stop "$FARGE" > /dev/null
tast C-b u
sjekk "C-b u åpner innstillingene" har 'kortdesign +│ vanlig  minimal'
tast Down Down Right
sjekk "orden mappe gir navnet på repoet med strek på begge sider" linje_har 4 '^─ ▾  nerdr ─+'
sjekk "og bare branchen under oppgaven" linje_har 7 '^│ main +│'
tast Right
sjekk "orden aktivitet har ingen overskrifter" mangler '^ (aktive|ledige)'
tast Right Up Up Right Escape
sjekk "Esc lukker menyen" mangler 'kortdesign +│ vanlig'
sjekk "resten av testen bruker minimal" inneholder "$(innstilling utseende)" 'plass=minimal'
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
sjekk "gamma står under alfa med ◐, og uten oppgave er sesjonen tittelen" linje_har 6 '^  ◐  nerdr +<1m │'
sjekk "beta har ingen Claude og vises ikke" linje_mangler 7 '[◐●○◆◌]'

# Ramme står to over kortdesign, der innstillingene åpner.
tast C-b u Up Up Right Right Escape
sjekk "terminalen i et vindu har agentlista og panen i hver sin ramme, inntil hverandre" linje_har 1 '^╭─+╮╭─+╮$'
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

tast Enter
sjekk "Enter går inn i alfa" i_panen
tast -l 'hei æ'
tast Enter
sjekk "det du skriver i panen, havner i alfa" i_pane "$ALFA" 'hei æ'
tast M-b
tast Enter
sjekk "Alt+b blir ESC b" i_pane "$ALFA" '^[b'
tast Escape
sleep 0.3
tast -l 'esc'
tast Enter
sjekk "Esc går til programmet" i_pane "$ALFA" '^[esc'
sjekk "og du blir i panen" i_panen
vert set-buffer -b test "$(printf 'linje én\n$HOME "to"')"
vert paste-buffer -p -d -b test -t vert
tast Enter
sjekk "innliming starter med ^[[200~" i_pane "$ALFA" '^[[200~linje én'
sjekk "innliming slutter med ^[[201~, uten at tmux utvider \$HOME" i_pane "$ALFA" '$HOME "to"^[[201~'
hjul 64 40 4
tast Enter
sjekk "musehjulet kommer fram i alfa, regnet fra boksen" i_pane "$ALFA" '^[[<64;'
tast -l "$(printf '\033[I')"
tast Enter
sjekk "fokus fra vertsterminalen kommer fram i alfa" i_pane "$ALFA" '^[[I'
tast C-b C-b
tast Enter
sjekk "prefikset to ganger sender prefikset til alfa" i_pane "$ALFA" '^B'
status "$ALFA" idle
sjekk "alfa blir ferdig mens du er inne, og er fortsatt aktiv, med ◆" linje_har 5 '^▎ ◆  Fiks testene'
status "$ALFA" blocked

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
tast C-b w
sjekk "C-b w i panen går ut" i_lista

status "$GAMMA" idle
sjekk "gamma blir ferdig og havner øverst under aktive med ◆" linje_har 5 '^  ◆  nerdr +<1m │'
sjekk "alfa står rett under" linje_har 6 '^▎ ●  Fiks testene'

tast k Enter
sjekk "k og Enter går inn i gamma" i_panen
tast C-b w
sjekk "når du går ut, står gamma under ledige med ○" linje_har 9 '^▎ ○  nerdr'
sjekk "streken over ledige går helt ut og treffer skillestreken" linje_har 7 '^─+┤'
sjekk "og ledige står under streken" linje_har 8 '^ ledige +│'
sjekk "nerdr har skrevet når du var inne i gamma, i etiketten nerdr.sett" sett_er_tall "$GAMMA"

tast Up
sjekk "↑ opp til alfa bytter ikke" linje_har 9 '^▎ ○  nerdr'
tast Down q n
sjekk "q og n gjør ingenting i agentlista" linje_har 9 '^▎ ○  nerdr'
klikk 5 9
sjekk "klikk på gamma går inn i den" i_panen
tast C-b w
sjekk "tilbake i agentlista" i_lista

sjekk "nederst i agentlista er det ingen knapper" linje_har 20 '^ +│'
# Snarveier står nederst i innstillingene.
tast C-b u Down Down Down Down Down Right Escape
sjekk "snarveiene nederst viser hent samtale med tasten" har 'hent samtale +C-b r'
klikk_paa 'handlinger'
sjekk "klikk på «handlinger» åpner handlingene" har 'tilbake til agentlista'
tast Escape
sjekk "Esc lukker handlingene" mangler 'tilbake til agentlista'
tast C-b u Down Down Down Down Down Left Escape
sjekk "og snarveiene kan slås av igjen" mangler 'hent samtale'
tast C-b '?'
sjekk "C-b ? viser hjelpen med C-b f" har 'C-b f +ny sesjon'
tast x
sjekk "en tast lukker hjelpen igjen" mangler 'trykk en tast for å lukke'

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
sjekk "Enter starter sesjonen prosjekt.ny i mappa" er "$(cd "$KONFIG/git/prosjekt.ny" && pwd -P)" mappe_til prosjekt.ny
NY=$(id_for prosjekt.ny)
sjekk "med claude" i_pane "$NY" 'claude'
sjekk "og miljøet til nerdr, ikke kjernens" i_pane "$NY" 'miljø fra-nerdr'
sjekk "nerdr er inne i prosjekt.ny, øverst med ◌" linje_har 5 '^▎ ◌  prosjekt\.ny'
sjekk "og tastene går dit" i_panen

status "$NY" idle
sjekk "med status får prosjekt.ny vanlig merke, og er fortsatt aktiv" linje_har 5 '^▎ ○  prosjekt\.ny'

tast C-b f
sjekk "C-b f åpner popupen fra panen" har 'mappe ›'
tast -l pny
sjekk "«pny» igjen" linje_har 3 '1/6'
tast Enter
sjekk "samme mappe igjen gir sesjonen prosjekt.ny-2 i mappa" er "$(cd "$KONFIG/git/prosjekt.ny" && pwd -P)" mappe_til prosjekt.ny-2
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
sjekk "Enter starter sesjonen annet med claude --resume abc-123" sesjon_har annet 'claude --resume abc-123'
sjekk "nerdr er inne i annet" i_panen

tast C-b f
sjekk "popupen åpner" har 'mappe ›'
tast Escape
sjekk "Esc lukker popupen" mangler 'mappe ›'
sjekk "Esc går tilbake til agentlista" i_lista
sjekk "Esc starter ingen ny sesjon" er 6 antall_terminaler

# De to som starter, står øverst blant de aktive, over alfa.
tast Up Up Up Up Up Up Up Up Down Down Enter
sjekk "↑ til toppen, ↓ ned til alfa og Enter viser den" linje_har 7 '^▎ ●  Fiks testene +<1m │'

tast C-b :
sjekk "C-b : åpner handlingene" har '⏎ kjør · klikk · esc lukk'
tast -l terminal
sjekk "søket står i feltet før det klikkes på treffet" har '› terminal'
klikk_paa 'ny terminal'
sjekk "«ny terminal» starter et skall i sesjonen til alfa" er 2 antall_i_sesjon "$ALFA_NAVN"
sjekk "og viser det som fane to, med nummeret sitt" linje_har 2 '││ +nerdr-3 +\S+ +claude +(× +)?1 [^ ]+ +× +\+'
sjekk "skallet står i mappa til alfa" er "$MAPPE" mappe_til_siste "$ALFA_NAVN"
tast C-b '&'
sjekk "C-b & på en fane blant flere spør om fanen" har 'lukke fanen\?'
tast y
sjekk "y stopper bare skallet" er 1 antall_i_sesjon "$ALFA_NAVN"
tast C-b w
sjekk "+ står sist etter fanene, før lukk nerdr" linje_har 2 '×  \+ +lukk nerdr │$'

# En terminal til i sesjonen til alfa er en fane ved siden av Claude-en.
FANE=$(cd "$MAPPE" && kjerne start --json --session "$ALFA_SESJON" -- sh -c 'echo i fane to; exec cat' | grep -o '"id":"t[0-9]*"' | cut -d'"' -f4)
kjerne label "$FANE" nerdr.startet=1 > /dev/null
sjekk "to faner øverst, og terminalen har nummeret sitt" linje_har 2 '││ +nerdr-3 +\S+ +[^ ]+ +(× +)?1 [^ ]+ +(× +)?\+'
tast Enter C-b n
sjekk "C-b n viser fane to" har 'i fane to'
tast C-b l
sjekk "C-b l går tilbake til Claude-en" har 'Do you want to proceed\?'
tast C-b 1
sjekk "C-b 1 går til fane to" har 'i fane to'
tast C-b 0
sjekk "C-b 0 går til Claude-en" har 'Do you want to proceed\?'
klikk "$(fane_to navn)" 2
sjekk "klikk på fane to viser den" har 'i fane to'
tast C-b w Enter
sjekk "C-b w og Enter går inn i Claude-en" har 'Do you want to proceed\?'
kjerne stop "$FANE" > /dev/null
sjekk "bare én fane står igjen når terminalen er borte" linje_har 2 '││ +nerdr-3 +\S+ +[^ ]+ × +\+ +lukk nerdr │$'

# Det som står i alfa, markeres og kopieres uten at noe går til terminalen.
# Fokusrapportene fra bytte av terminal står foran teksten på linja, så den
# får en linje for seg selv.
kjerne send "$ALFA" '' --enter > /dev/null
kjerne send "$ALFA" 'skriv:kopier meg' --enter > /dev/null
sjekk "linja står i alfa" har 'kopier meg'
tast C-b '['
sjekk "C-b [ starter kopimodus, og det står på rammen" linje_har 3 ' kopi '
sjekk "hintet står nederst" har 'v marker · y kopier · q ut'
tast k w v e y
sjekk "k w v e y kopierer det siste ordet på linja over" er meg cat "$KONFIG/kopiert"
sjekk "y går ut av kopimodus" mangler 'v marker'
tast C-b '[' q
sjekk "q går ut" linje_mangler 3 ' kopi '
# Sporer programmet musen, går draget til det. Uten det markerer nerdr.
rm "$KONFIG/kopiert"
kjerne send "$ALFA" 'mus:av' --enter > /dev/null
RAD=$(rad_med 'kopier meg')
sleep 0.3
dra 39 "$RAD" 61 "$RAD"
sjekk "å dra over teksten kopierer den" er 'kopier meg' cat "$KONFIG/kopiert"
sjekk "kopiert står på rammen" linje_har 3 ' kopiert '

# Historikken: musesporingen er av, så hjulet er nerdr sitt.
i=1
while [ $i -le 25 ]; do
  kjerne send "$ALFA" "$(printf 'skriv:historikk %02d' $i)" --enter > /dev/null
  i=$((i + 1))
done
sjekk "de siste linjene står på skjermen" har 'historikk 25'
sjekk "de første har rullet ut av skjermen" mangler 'historikk 01'
i=0
while [ $i -lt 6 ]; do hjul 64 40 4; i=$((i + 1)); done
sjekk "hjulet opp viser historikken, og ikke bunnen" mangler 'historikk 25'
sjekk "linjer fra historikken står i panen" har 'historikk [0-9][0-9]'
sjekk "rammen viser hvor langt opp du er" linje_har 3 ' [0-9]+/[0-9]+ '
rm "$KONFIG/kopiert"
RAD=$(rad_med 'historikk [0-9][0-9]')
dra 39 "$RAD" 61 "$((RAD + 1))"
sjekk "å dra over historikken kopierer to linjer" er 2 grep -c '^historikk [0-9][0-9]$' "$KONFIG/kopiert"
i=0
while [ $i -lt 40 ]; do hjul 65 40 4; i=$((i + 1)); done
sjekk "hjulet ned går tilbake til bunnen" har 'historikk 25'
sjekk "og rullemerket på rammen er borte" linje_mangler 3 ' [0-9]+/[0-9]+ '
kjerne send "$ALFA" 'mus:på' --enter > /dev/null
tast C-b w

tast C-b ')'
sjekk "C-b ) går til neste Claude" linje_mangler 7 '^▎'
tast C-b '('
sjekk "C-b ( går tilbake til alfa" linje_har 7 '^▎ ●  Fiks testene +<1m │'
tast C-b
sjekk "C-b viser prefikstastene nederst i agentlista" linje_har 20 'C-b … f ny · w agentlista · \? mer'
sjekk "og toppen er den samme" linje_har 1 '^ nerdr [0-9].* \? hjelp │'
tast w

# Ramme står over bredde, som står over kortdesign, der menyen åpner.
tast C-b u Up Up Right Escape
sjekk "med linjer rundt panene er det ingen bokser" mangler '╰'
tast C-b u Up Up Left Escape
sjekk "boksen er tilbake" har '╰'

tast Up Up Up Up Up Up Up Up
i=0
while [ $i -lt 14 ]; do
  i=$((i + 1))
  start_falsk "$MAPPE" status=idle tittel= > "$KJ/ekstra$i"
done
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
  kjerne stop "$(cat "$KJ/ekstra$i")" > /dev/null
done
sjekk "når alt får plass igjen, er pilene borte" mangler ' [↑↓] '
sjekk "og den valgte som ble stoppet, har gitt plassen til en annen" har '^▎ '
tast Up Up Up Up Up Up Up Up Down Down Enter C-b w

LUKK=$(start_falsk "$MAPPE" status=idle 'tittel=✳ Lukk meg')
sjekk "en Claude til i agentlista" har 'Lukk meg'
rad=$(rad_med 'Lukk meg')
sjekk "uten musen over kortet er det ingen ×" linje_mangler "$rad" '×'
beveg 10 "$rad"
sjekk "med musen over kortet står × der tiden var" linje_har "$rad" 'Lukk meg +×  │'
klikk 34 "$rad"
sjekk "klikk ved siden av × spør" har 'lukke sesjonen\? '
sjekk "om Claude-en med oppgaven" har '«Lukk meg»\.'
svar=$(rad_med ' avbryt ')
klikk "$(kolonne "$svar" ' avbryt ')" "$svar"
sjekk "klikk på «avbryt» lukker popupen" mangler 'lukke sesjonen'
sjekk "og lar terminalen stå" i_pane "$LUKK" 'Do you want'
klikk 33 "$rad"
klikk "$(kolonne "$svar" ' lukk ')" "$svar"
sjekk "klikk på «lukk» stopper terminalen" uten_terminal "$LUKK"
sjekk "og kortet er borte" mangler 'Lukk meg'

# En Claude nerdr har startet, som avslutter med en feil, står til du lukker den.
FEIL=$(start_falsk "$MAPPE" status=idle 'tittel=✳ Feiler')
kjerne label "$FEIL" nerdr.startet=1 nerdr.claude=1 > /dev/null
sjekk "Claude-en som skal feile, står i agentlista" har 'Feiler'
kjerne send "$FEIL" 'slutt:127' --enter > /dev/null
sjekk "avsluttet med 127 gir kortet koden" har 'avsluttet, kode 127'
rad=$(rad_med 'avsluttet, kode 127')
beveg 10 "$rad"
klikk 33 "$rad"
sjekk "× lukker den uten å spørre" uten_terminal "$FEIL"
sjekk "og kortet er borte" mangler 'avsluttet, kode'
FERDIG=$(start_falsk "$MAPPE" status=idle 'tittel=✳ Ferdig')
kjerne label "$FERDIG" nerdr.startet=1 nerdr.claude=1 > /dev/null
sjekk "Claude-en som skal avslutte, står i agentlista" har 'Ferdig'
kjerne send "$FERDIG" 'slutt:0' --enter > /dev/null
sjekk "avsluttet med 0 stoppes av nerdr" uten_terminal "$FERDIG"
sjekk "og kortet er borte" mangler 'Ferdig'

dra 36 8 46 8
sjekk "å dra i streken gjør agentlista bredere" linje_har 7 '^▎ ●  Fiks testene +<1m +││'
sjekk "bredden står i fila" er 46 innstilling liste
klikk 46 8
klikk 46 8
sjekk "dobbeltklikk på streken gjør agentlista til en stripe" linje_har 7 '^▎● ││'
sjekk "med bare tegnene" mangler 'Fiks testene'
sjekk "også i fila" er '46 stripe' innstilling liste
klikk 4 8
klikk 4 8
sjekk "dobbeltklikk igjen gir bredden tilbake" linje_har 7 '^▎ ●  Fiks testene +<1m +││'
tast C-b b
sjekk "C-b b gjør også agentlista til en stripe" linje_har 7 '^▎● ││'
tast C-b b
sjekk "og C-b b igjen gir bredden tilbake" linje_har 7 '^▎ ●  Fiks testene +<1m +││'
dra 46 8 2 8
sjekk "å dra streken helt inn gir stripa" linje_har 7 '^▎● ││'
tast C-b
sjekk "fra stripa står hintet over panen" linje_har 20 '^ C-b … f ny · w agentlista · \? mer'
tast w
dra 4 8 36 8
sjekk "og å dra den ut gir agentlista tilbake" linje_har 7 '^▎ ●  Fiks testene +<1m +│'

klikk_paa '○  nerdr '
sjekk "klikk på gamma går inn i den" i_panen
tast C-b '$'
sjekk "C-b \$ åpner feltet for nytt navn med navnet på sesjonen" har '│ › nerdr +│'
tast C-u
tast -l "$ALFA_NAVN"
tast Enter
sjekk "et navn en annen sesjon har, gir en melding" har "en annen sesjon heter «${ALFA_NAVN}»"
sjekk "og feltet står åpent" har 'nytt navn på sesjonen'
tast C-u
tast -l gamma-navn
tast Enter
sjekk "nytt navn lukker feltet" mangler 'nytt navn på sesjonen'
sjekk "og navnet står på kortet" har '○  gamma-navn +'
sjekk "og foran fanene" linje_har 2 '││ +gamma-navn +'
sjekk "og i kjernen" er 1 antall_i_sesjon gamma-navn
tast C-b w

tast C-b F
sjekk "C-b F starter en chat uten velgeren" sesjon_har chat claude
sjekk "i en mappe for chat, som lages" chat_i_mappa

tast C-b w
klikk_paa 'lukk nerdr'
sjekk "klikk på «lukk nerdr» avslutter" vert_har vert 'nerdr avsluttet 0'
sjekk "og Claude-ene kjører videre i kjernen" i_pane "$ALFA" 'historikk 25'

# Etter en omstart har kortene de samme merkene, fordi tiden og når du sist
# var inne, står i kjernen.
vert kill-session -t vert
vert new-session -d -s vert -x 110 -y 20 "env $MILJO $NERDR --tui; sleep 30"
sjekk "etter omstart spør alfa fortsatt, blant de aktive" har '^  ●  Fiks testene'
sjekk "og gamma er ledig, fordi du har sett den" har '^  ○  gamma-navn'
sjekk "og ingen er ulest" mangler '◆'
klikk_paa 'lukk nerdr'

# Igjen er bare en Claude i en vanlig terminal, med testen som prosessen.
start_kjerne tom
printf '{"kind":"interactive","status":"idle"}' > "$KONFIG/sessions/$$.json"
vert new-session -d -s tom -x 110 -y 20 "env $MILJO NERDR_PREFIKS=C-a NERDR_CORE_SOCKET=$KJ/tom.sock $NERDR --tui; echo nerdr avsluttet \$?; sleep 30"
skjerm_til=tom
sjekk "uten Claude forklarer nerdr hva lista er" vert_har tom 'Her er det tomt foreløpig'
sjekk "og at én Claude kjører utenfor nerdr" vert_har tom 'Du har én Claude åpen i en vanlig'
vert send-keys -t tom C-a
sjekk "NERDR_PREFIKS gir et annet prefiks, og hintet viser det" vert_har tom 'C-a … f ny · w agentlista'
vert send-keys -t tom w q C-a d
sjekk "q gjør ingenting, og C-a d avslutter" vert_har tom 'nerdr avsluttet 0'

printf '#!/bin/sh\n%s --tui\necho slutt $?\nexec cat\n' "$NERDR" > "$KONFIG/inne.sh"
INNE=$(cd "$MAPPE" && kjerne start --json -- sh "$KONFIG/inne.sh" | grep -o '"id":"t[0-9]*"' | cut -d'"' -f4)
sjekk "inne i en terminal i kjernen sier nerdr fra og avslutter" i_pane "$INNE" 'du er allerede inne i nerdr.'
sjekk "med 1" i_pane "$INNE" 'slutt 1'
sjekk "uten nerdr-core sier nerdr fra" inneholder "$(NERDR_CORE=/finnes/ikke NERDR_CORE_SOCKET=$KJ/ingen.sock "$NERDR" --tui 2>&1)" 'Fant ikke eller kunne ikke starte /finnes/ikke'

echo "$antall sjekker, alle grønne"
