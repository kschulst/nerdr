#!/bin/sh
# Åpner nerdr.app mot en egen kjerne, til skjermbilder uten ditt eget arbeid på
# skjermen. Seks ekte Claude-er jobber med nerdr i en klone av repoet, hver i
# sitt worktree. Kjernen og Claude-ene er borte når appen avsluttes med Cmd+Q.
#
# Første gang spør Claude Code i hver mappe om du stoler på den. Tilstandene
# styres med promptene og --permission-mode, og «jobber» varer bare til den er
# ferdig. Fra oppsettet ditt får Claude-ene bare innloggingen og modellen, så
# hooks, plugins og tillatelser ikke endrer hva de spør om. Den som vises, har
# hele oppsettet ditt, så statuslinja er med. Klonen har ingen
# origin, så ingenting kan pushes, og byggene er stengt, så ingen bygger GPUI.
#
# Bygg først: cargo build --release -p nerdr-core -p nerdr-app
set -eu
rot=$(cd "$(dirname "$0")/.." && pwd)
bygg=$rot/target/release
skall=${SHELL:-/bin/sh}
# Alltid de samme mappene, så Claude Code bare spør én gang om hver. Med
# NERDR_EKSEMPEL=~/git står det ~/git/nerdr i Claude Code.
eksempel=${NERDR_EKSEMPEL:-${XDG_DATA_HOME:-$HOME/.local/share}/nerdr/eksempel}
nerdr=$eksempel/nerdr
merke=$nerdr/.git/nerdr-eksempel
if [ -e "$nerdr" ] && [ ! -e "$merke" ]; then
  echo "nerdr: $nerdr finnes og er ikke fra eksempel.sh" >&2
  exit 1
fi
stengt='Bash(cargo:*),Bash(zig:*),Bash(scripts/tui-test.sh:*),Bash(scripts/app.sh:*),Bash(scripts/installer-test.sh:*),Bash(core/scripts/fetch-ghostty.sh:*)'
# Kort, så socketen holder seg under grensen på 104 byte.
tmp=$(mktemp -d /tmp/ne-XXXX)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM
unset NERDR_CORE NERDR_CORE_TERMINAL
export NERDR_CORE_SOCKET="$tmp/k.sock" NERDR_CORE_SESSION=eksempel
# Ellers står «Update available» i statuslinja når Claude Code er utdatert.
export DISABLE_AUTOUPDATER=1

"$rot/scripts/pakk-app.sh" "$bygg" "$tmp/nerdr.app" > /dev/null

mkdir "$tmp/state"
XDG_STATE_HOME="$tmp/state" "$bygg/nerdr-core" server < /dev/null > /dev/null 2> "$tmp/feil" &
server=$!
trap 'kill $server 2> /dev/null; rm -rf "$tmp"' EXIT
i=0
until [ -S "$NERDR_CORE_SOCKET" ]; do
  i=$((i + 1))
  [ $i -lt 100 ] || { echo "nerdr: kjernen startet ikke:" >&2; cat "$tmp/feil" >&2; exit 1; }
  sleep 0.05
done

kjerne() { "$bygg/nerdr-core" "$@"; }

python3 -I - "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/settings.json" > "$tmp/claude.json" <<'EOF'
import json, sys
try:
    oppsett = json.load(open(sys.argv[1]))
except (OSError, ValueError):
    oppsett = {}
felt = ("env", "model", "apiKeyHelper", "awsAuthRefresh", "awsCredentialExport", "modelOverrides")
json.dump({k: oppsett[k] for k in felt if k in oppsett}, sys.stdout)
EOF

rm -rf "$nerdr"
mkdir -p "$eksempel"
git clone -q --local -b main "$rot" "$nerdr"
git -C "$nerdr" remote remove origin
touch "$merke"

# worktree <branch>: et worktree i klonen, slik `claude -w` lager dem.
worktree() {
  git -C "$nerdr" worktree add -q -b "$1" "$nerdr/.claude/worktrees/$1"
  echo "$nerdr/.claude/worktrees/$1"
}

# claude <mappe> <permission-mode|eget> <prompt> [sett|ulest]: Med «eget» får den
# hele oppsettet ditt. Med «sett» har du vært inne i den etter at den ble ferdig,
# med «ulest» før. Uten noen av dem regner appen den som ulest og TUI-en som sett.
claude() {
  mappe=$1 modus=$2 prompt=$3 lest=${4:-}
  if [ "$modus" = eget ]; then
    set -- --disallowedTools "$stengt"
  else
    set -- --permission-mode "$modus" --disallowedTools "$stengt" \
      --setting-sources project,local --settings "$tmp/claude.json" --strict-mcp-config
  fi
  id=$( (cd "$mappe" && kjerne start --json --session-name "$(basename "$mappe")" -- \
    "$skall" -l -i -c 'command claude "$@"' claude "$prompt" "$@") |
    sed -n 's/.*"id":"\(t[0-9]*\)".*/\1/p')
  kjerne label "$id" nerdr.startet=1 nerdr.claude=1 > /dev/null
  case $lest in
    ulest) kjerne label "$id" nerdr.sett=1 > /dev/null ;;
    sett)
      (kjerne wait "$id" --status working --timeout 600 &&
        kjerne wait "$id" --status idle,done --timeout 600 &&
        kjerne label "$id" "nerdr.sett=$(($(date +%s) * 1000 + 1000))") > /dev/null 2>&1 &
      ;;
  esac
  echo "$id"
}

claude "$(worktree innstillinger)" default 'Hvor lagrer nerdr-app innstillingene? Svar kort.' sett > /dev/null
claude "$(worktree json-rpc)" default \
  'Hvorfor snakker nerdr med nerdr-core over JSON-RPC på en Unix-socket? Svar kort.' sett > /dev/null
claude "$(worktree forklar-kjernen)" default \
  'Hvordan holder nerdr-core terminalene i live når nerdr er lukket? Svar kort.' ulest > /dev/null
# Med default spør den før den første kommandoen som ikke bare leser.
sporsmal=$(claude "$(worktree sok-i-terminalen)" default 'Legg til søk i terminalen i nerdr-app med Cmd+F.')
claude "$(worktree linux-bygg)" auto \
  'Få nerdr-core til å bygge på Linux, så den kan komme med i releasen.' > /dev/null
claude "$(worktree rullefelt)" auto \
  'Vis et rullefelt i terminalen i nerdr-app når det er historikk å rulle i.' > /dev/null
# Et kort svar, så headeren til Claude Code og samtalen får plass sammen.
forst=$(claude "$nerdr" eget 'Hva gjør scripts/tui-test.sh? Svar i tre korte punkter.')

# Appen åpnes først når kortene står slik de skal, så bildet kan tas med en gang.
echo "Venter til Claude-ene er klare …"
kjerne wait "$sporsmal" --status blocked --timeout 600 > /dev/null || true
kjerne wait "$forst" --status idle,done --timeout 600 > /dev/null || true
# Bildet skaleres ned på GitHub, og da er 13 for smått til å lese.
NERDR_FONT_SIZE=${NERDR_FONT_SIZE:-15} "$tmp/nerdr.app/Contents/MacOS/nerdr-app" "$forst"
