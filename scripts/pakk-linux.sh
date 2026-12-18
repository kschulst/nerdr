#!/bin/sh
# Pakker nerdr, nerdr-core, nerdr-tui og nerdr-app for Linux i en tar.gz med sjekksum, slik
# release.yml og linux-bygg.yml begge gjør det, og installer.sh forventer det.
#
#   scripts/pakk-linux.sh <mål> [byggmappe] [utmappe]
#
# Bygg først: cargo build --release --target <mål> --workspace
set -eu
rot=$(cd "$(dirname "$0")/.." && pwd)
maal=${1:?bruk: scripts/pakk-linux.sh <mål> [byggmappe] [utmappe]}
bygg=${2:-$rot/target/$maal/release}
ut=${3:-$rot/target}
navn=nerdr-$maal.tar.gz

pakke=$(mktemp -d)
trap 'rm -rf "$pakke"' EXIT
cp "$bygg/nerdr" "$bygg/nerdr-core" "$bygg/nerdr-tui" "$bygg/nerdr-app" "$pakke/"
# Ikonet til .desktop-filen som installer.sh lager. PNG-en er for installer.sh
# fra eldre releaser, som bare kjenner den.
cp "$rot/app/ikon.svg" "$pakke/nerdr.svg"
cp "$rot/app/ikon.png" "$pakke/nerdr.png"
cp "$rot/app/fonts/OFL.txt" "$pakke/JetBrainsMono-OFL.txt"

mkdir -p "$ut"
tar -czf "$ut/$navn" -C "$pakke" nerdr nerdr-core nerdr-tui nerdr-app nerdr.svg nerdr.png JetBrainsMono-OFL.txt
(cd "$ut" && sha256sum "$navn" > "$navn.sha256")
echo "Laget $ut/$navn."
