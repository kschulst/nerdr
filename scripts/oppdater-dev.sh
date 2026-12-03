#!/bin/sh
# Henter main og bygger release i dette repoet, så «nerdr dev.app» og `nerdr` er
# nyeste main neste gang de startes. Appen som kjører, må lukkes med Cmd+Q først.
#
#   scripts/oppdater-dev.sh
set -e
rot=$(cd "$(dirname "$0")/.." && pwd)

# Release-bygget her er det som brukes til daglig, så det bygges bare fra main.
gren=$(git -C "$rot" branch --show-current)
if [ "$gren" != main ]; then
  echo "nerdr dev: $rot står på $gren, ikke main. Bytt til main eller jobb i et worktree." >&2
  exit 1
fi
git -C "$rot" pull --ff-only --quiet
cargo build --release --quiet --manifest-path "$rot/Cargo.toml"
cargo build --release --quiet --manifest-path "$rot/Cargo.toml" -p nerdr-app

echo "nerdr dev: bygget $(git -C "$rot" log --oneline -1)"
if pgrep -f "$rot/target/release/nerdr-app" >/dev/null; then
  echo "nerdr dev: appen kjører med det gamle bygget. Lukk den med Cmd+Q og åpne den igjen."
fi
