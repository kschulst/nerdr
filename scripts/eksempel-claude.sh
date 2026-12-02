#!/bin/sh
# En falsk Claude med feil til skjermbildene fra scripts/eksempel.sh, fordi en
# ekte Claude ikke får en feil på bestilling.
printf '\033]2;✳ Bygg nerdr-core for Linux\007'
printf '\033]7501;state=error:app=claude-code\007'
printf '\033[2J\033[H'

o='\033[38;2;217;119;87m'
g='\033[38;5;245m'
r='\033[38;5;167m'
f='\033[1m'
n='\033[0m'
printf "${g}>${n} Få nerdr-core til å bygge på Linux, så den kan komme med i releasen\n\n"
printf "${o}●${n} ${f}Read${n}(core/docs/design.md)\n"
printf "  ${g}⎿${n}  Read 412 lines\n"
printf "${o}●${n} ${f}Search${n}(pattern: \"target_os = \\\\\"macos\\\\\"\", path: \"core\")\n"
printf "  ${g}⎿${n}  Found 9 files\n\n"
printf "${o}●${n} pty.rs har allerede en gren for alt som ikke er macOS. Det som mangler,\n"
printf "  er et Linux-mål i release.yml og at Ghostty bygges for det.\n\n"
printf "${o}●${n} ${f}Update${n}(.github/workflows/release.yml)\n"
printf "  ${g}⎿${n}  Updated with 6 additions\n\n"
printf "  ${r}⎿  API Error: Request timed out. Retrying in 32 seconds… (attempt 7/10)${n}\n"

stty -echo 2> /dev/null
exec cat > /dev/null
