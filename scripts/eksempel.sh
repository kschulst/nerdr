#!/bin/sh
# Åpner nerdr.app mot en egen kjerne, til skjermbilder uten ditt eget arbeid på
# skjermen: ett kort for hver tilstand. Fire ekte Claude-er jobber med nerdr i
# en klone av repoet, hver i sitt worktree, og én falsk viser en feil. Kjernen
# og Claude-ene er borte når appen avsluttes med Cmd+Q.
#
# Første gang spør Claude Code i hver mappe om du stoler på den. Tilstandene
# styres med promptene og --permission-mode, og «jobber» varer bare til den er
# ferdig. Klonen har ingen origin, så ingenting kan pushes, og byggene er stengt,
# så ingen bygger GPUI.
#
# Bygg først: cargo build --release -p nerdr-core -p nerdr-app
set -eu
rot=$(cd "$(dirname "$0")/.." && pwd)
bygg=$rot/target/release
skall=${SHELL:-/bin/sh}
# Alltid de samme mappene, så Claude Code bare spør én gang om hver.
eksempel=${XDG_DATA_HOME:-$HOME/.local/share}/nerdr/eksempel
nerdr=$eksempel/nerdr
stengt='Bash(cargo:*),Bash(zig:*),Bash(scripts/tui-test.sh:*),Bash(scripts/app.sh:*),Bash(scripts/installer-test.sh:*),Bash(core/scripts/fetch-ghostty.sh:*)'
# Kort, så socketen holder seg under grensen på 104 byte.
tmp=$(mktemp -d /tmp/ne-XXXX)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM
unset NERDR_CORE NERDR_CORE_TERMINAL
export NERDR_CORE_SOCKET="$tmp/k.sock" NERDR_CORE_SESSION=eksempel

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

rm -rf "$eksempel"
mkdir -p "$eksempel"
git clone -q --local -b main "$rot" "$nerdr"
git -C "$nerdr" remote remove origin

# worktree <branch>: et worktree i klonen, slik `claude -w` lager dem.
worktree() {
  git -C "$nerdr" worktree add -q -b "$1" "$nerdr/.claude/worktrees/$1"
  echo "$nerdr/.claude/worktrees/$1"
}

# claude <mappe> <permission-mode> <prompt> [sett|ulest]: Med «sett» har du vært
# inne i den etter at den ble ferdig, med «ulest» før. Uten noen av dem regner
# appen den som ulest og TUI-en som sett.
claude() {
  id=$( (cd "$1" && kjerne start --json --session-name "$(basename "$1")" -- \
    "$skall" -l -i -c 'claude "$@"' claude "$3" --permission-mode "$2" --disallowedTools "$stengt") |
    sed -n 's/.*"id":"\(t[0-9]*\)".*/\1/p')
  kjerne label "$id" nerdr.startet=1 nerdr.claude=1 > /dev/null
  case ${4:-} in
    ulest) kjerne label "$id" nerdr.sett=1 > /dev/null ;;
    sett)
      (kjerne wait "$id" --status working --timeout 600 &&
        kjerne wait "$id" --status idle,done --timeout 600 &&
        kjerne label "$id" "nerdr.sett=$(($(date +%s) * 1000 + 1000))") > /dev/null 2>&1 &
      ;;
  esac
  echo "$id"
}

claude "$nerdr" default 'Hva gjør scripts/tui-test.sh? Svar kort.' sett > /dev/null
claude "$(worktree forklar-kjernen)" default \
  'Hvordan holder nerdr-core terminalene i live når nerdr er lukket? Svar kort.' ulest > /dev/null
(cd "$(worktree linux-bygg)" && kjerne start --session-name linux-bygg -- sh "$rot/scripts/eksempel-claude.sh") > /dev/null
forst=$(claude "$(worktree app-i-release)" acceptEdits \
  'Gjør punktet «Release og installer» i docs/release-todo.md.')
claude "$(worktree jetbrains-mono)" default \
  'Legg JetBrains Mono NL inn i appen, som punktet «Fonten» i docs/release-todo.md.' > /dev/null

"$tmp/nerdr.app/Contents/MacOS/nerdr-app" "$forst"
