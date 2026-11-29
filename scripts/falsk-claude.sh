#!/bin/sh
# Later som Claude Code: setter tittelen med ✳, melder tilstanden med OSC 7501,
# ber om bracketed paste, fokusrapporter og mus i SGR-koding, skriver farger og
# en åpen dialog, og skriver ut linjene som kommer inn. Escape-tegn og Ctrl+B
# står som ^[ og ^B, så taster, musen og markørene for innliming kan leses av
# testen.
#
# `status=<tilstand>` og `tittel=<tittel>` blant argumentene gjelder fra
# starten, og andre argumenter hoppes over. Linjer som kommer inn, kan være:
#   status:<tilstand>  melder en ny tilstand
#   slutt:<kode>       avslutter med koden
#   mus:av, mus:på     slår musesporingen av og på
#   skriv:<tekst>      skriver teksten uten escape-tegn og innlimingsmarkører
tittel='✳ Fiks testene'
status=
for a in "$@"; do
  case $a in
    status=*) status=${a#status=} ;;
    tittel=*) tittel=${a#tittel=} ;;
  esac
done
meld() { printf '\033]7501;state=%s:app=claude-code\007' "$1"; }

# Bare det som skrives ut her, står på skjermen, ikke ekkoet fra terminalen.
stty -echo 2> /dev/null
printf '\033]2;%s\007' "$tittel"
[ -z "$status" ] || meld "$status"
printf '\033[?2004h\033[?1004h\033[?1000h\033[?1006h'
printf '\033[38;2;217;119;87m● Claude\033[0m skriver \033[1mfet\033[0m og \033[48;5;22m grønn bakgrunn \033[0m\n'
printf 'Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel\n漢字 x\n'
esc=$(printf '\033')
ctrl_b=$(printf '\002')
while IFS= read -r linje; do
  # Kommandoene fra testen kommer som innliming, og fokusrapporter kan stå
  # foran, så markørene og rapportene må bort først.
  kommando=$(printf '%s' "$linje" | sed -e "s/$esc\[20[01]~//g" -e "s/$esc\[[IO]//g")
  case $kommando in
    status:*) meld "${kommando#status:}" ;;
    slutt:*) exit "${kommando#slutt:}" ;;
    mus:av) printf '\033[?1000l\033[?1006l' ;;
    mus:på) printf '\033[?1000h\033[?1006h' ;;
    skriv:*) printf '%s\n' "${kommando#skriv:}" ;;
    *) printf '%s\n' "$(printf '%s' "$linje" | sed -e "s/$esc/^[/g" -e "s/$ctrl_b/^B/g")" ;;
  esac
done
