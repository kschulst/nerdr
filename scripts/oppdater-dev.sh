#!/bin/sh
# Henter main, bygger release i dette repoet og starter «nerdr dev.app» på nytt med
# bygget. `nerdr` i terminalen er nyeste main neste gang den startes.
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

# Kjernen står i «nerdr dev.app», fra scripts/app-dev.sh. Terminalene lever i kjernen,
# så de er der igjen når appen startes på nytt.
app="$HOME/Applications/nerdr dev.app"
if [ ! -d "$app" ]; then
  echo "nerdr dev: $app finnes ikke. Lag den med scripts/app-dev.sh." >&2
  exit 1
fi
if pkill -f "$rot/target/release/nerdr-app"; then
  while pgrep -f "$rot/target/release/nerdr-app" >/dev/null; do sleep 0.1; done
fi
open "$app"
echo "nerdr dev: startet mot kjernen $(sed -n 's/.*NERDR_CORE_SESSION=\([^ ]*\).*/\1/p' "$app/Contents/MacOS/nerdr")"
