#!/bin/sh
# Later som Claude Code: setter tittelen med ✳, melder tilstanden med OSC 7501,
# ber om bracketed paste og mus i SGR-koding, skriver farger og en åpen dialog,
# og skriver ut linjene som kommer inn, uten markørene for innliming.
#
# `status=<tilstand>` og `tittel=<tittel>` blant argumentene gjelder fra
# starten, og andre argumenter hoppes over. En linje med `status:<tilstand>`
# melder en ny tilstand, og `slutt:<kode>` avslutter med koden.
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
printf '\033[?2004h\033[?1000h\033[?1006h'
printf '\033[38;2;217;119;87m● Claude\033[0m skriver \033[1mfet\033[0m og \033[48;5;22m grønn bakgrunn \033[0m\n'
printf 'Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel\n漢字 x\n'
esc=$(printf '\033')
while IFS= read -r linje; do
  linje=$(printf '%s' "$linje" | sed "s/$esc\[20[01]~//g")
  case $linje in
    status:*) meld "${linje#status:}" ;;
    slutt:*) exit "${linje#slutt:}" ;;
    *) printf '%s\n' "$linje" ;;
  esac
done
