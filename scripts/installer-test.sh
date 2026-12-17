#!/bin/sh
# Kjører installer.sh og avinstaller.sh mot en release i en lokal mappe og et
# falskt HOME, så verken en ekte release eller brukerens mapper røres. Bygg med
# `cargo build` først.
NERDR=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) maal=aarch64-apple-darwin ;;
  Darwin-x86_64) maal=x86_64-apple-darwin ;;
  *) echo "installer-test: releasen finnes bare for macOS." >&2; exit 1 ;;
esac
pakke=nerdr-$maal.tar.gz
mkdir -p "$T/pakke"
cp "$NERDR/target/debug/nerdr" "$NERDR/target/debug/nerdr-core" "$NERDR/target/debug/nerdr-tui" "$T/pakke/"
# Installeren starter ikke appen, så en falsk holder, og GPUI trenger ikke bygges.
mkdir -p "$T/pakke/nerdr.app/Contents/MacOS"
echo ny > "$T/pakke/nerdr.app/Contents/MacOS/nerdr-app"
# v0.1.0 er som releasene fra før appen og nerdr-tui kom med.
mkdir -p "$T/releases/latest/download" "$T/releases/download/v0.1.0"
tar -czf "$T/releases/latest/download/$pakke" -C "$T/pakke" nerdr nerdr-core nerdr-tui nerdr.app
tar -czf "$T/releases/download/v0.1.0/$pakke" -C "$T/pakke" nerdr nerdr-core
for mappe in latest/download download/v0.1.0; do
  (cd "$T/releases/$mappe" && shasum -a 256 "$pakke" > "$pakke.sha256")
done

# Variabler gis som argumenter, siden `VAR=x funksjon` blir stående i sh.
# CLAUDE_CONFIG_DIR settes alltid, så den ekte ~/.claude aldri røres.
# Uten linjene som er like hver gang. hele_installer viser dem.
installer() {
  hele_installer "$@" | grep -v -e '^$' -e '^  nerdr-core ' -e '^  nerdr-tui ' -e '^For å starte' -e '^Til da' -e '^Avinstaller med' -e 'avinstaller.sh | sh$'
}
hele_installer() {
  env HOME="$T/hjem" CLAUDE_CONFIG_DIR="$T/hjem/.claude" NERDR_URL="file://$T/releases" SHELL=/bin/zsh "$@" sh "$NERDR/scripts/installer.sh" 2>&1 |
    sed -e "s|$T/hjem|~|g" -e "s|$T|T|g"
}
avinstaller() {
  env HOME="$T/hjem" CLAUDE_CONFIG_DIR="$T/hjem/.claude" sh "$NERDR/scripts/avinstaller.sh" | sed "s|$T/hjem|~|"
}
nytt_hjem() {
  rm -rf "$T/hjem"
  for mappe in "$@"; do mkdir -p "$T/hjem/$mappe"; done
}

echo "=== hele utskriften, når mappa ikke står i PATH ==="
nytt_hjem
hele_installer

echo "=== med ~/opt/bin og ~/bin havner nerdr og nerdr-core i ~/opt/bin ==="
nytt_hjem opt/bin bin
installer
ls "$T/hjem/opt/bin"

echo "=== med bare ~/bin havner den i ~/bin ==="
nytt_hjem bin
installer

echo "=== uten noen av dem lages ~/.local/bin ==="
nytt_hjem
installer

echo "=== ligger den i ~/.local/bin, oppdateres den der selv om ~/bin finnes ==="
mkdir -p "$T/hjem/bin"
installer

echo "=== en mappe i PATH velges framfor en som bare finnes ==="
nytt_hjem opt/bin bin
installer PATH="$T/hjem/bin:$PATH"

echo "=== en oppdatering sier hvilken versjon den kom fra ==="
nytt_hjem .local/bin
printf '#!/bin/sh\necho "nerdr 0.13.0"\n' > "$T/hjem/.local/bin/nerdr"
chmod +x "$T/hjem/.local/bin/nerdr"
installer | grep '^nerdr '
installer | grep '^nerdr '

echo "=== en lenke i ~/opt/bin røres ikke (exit=1) ==="
nytt_hjem opt/bin
ln -s /et/annet/sted "$T/hjem/opt/bin/nerdr"
installer
echo "exit=$(env HOME="$T/hjem" CLAUDE_CONFIG_DIR="$T/hjem/.claude" NERDR_URL="file://$T/releases" sh "$NERDR/scripts/installer.sh" >/dev/null 2>&1; echo $?)"

echo "=== NERDR_VERSJON=v0.1.0 henter den versjonen, uten appen, v9 finnes ikke ==="
nytt_hjem
installer NERDR_VERSJON=v0.1.0
installer NERDR_VERSJON=v9 | grep -v '^curl:'

echo "=== feil sjekksum installerer ingenting ==="
nytt_hjem
printf '%064d  %s\n' 0 "$pakke" > "$T/releases/latest/download/$pakke.sha256"
installer
ls "$T/hjem/.local/bin" 2>/dev/null
(cd "$T/releases/latest/download" && shasum -a 256 "$pakke" > "$pakke.sha256")

echo "=== nerdr.app havner i ~/Applications ==="
nytt_hjem
installer | grep nerdr.app
ls -A "$T/hjem/Applications"

echo "=== oppdatering erstatter hele appen ==="
echo gammel > "$T/hjem/Applications/nerdr.app/Contents/MacOS/rest"
installer | grep nerdr.app
ls -A "$T/hjem/Applications"
ls -A "$T/hjem/Applications/nerdr.app/Contents/MacOS"

echo "=== en lenke som nerdr.app røres ikke, resten installeres ==="
nytt_hjem Applications opt/bin
ln -s /et/annet/sted "$T/hjem/Applications/nerdr.app"
installer | grep 'nerdr.app er'
ls "$T/hjem/opt/bin"

echo "=== avinstaller fjerner filene og appen, og lar lenken stå ==="
nytt_hjem opt/bin bin Applications
ln -s /et/annet/sted "$T/hjem/opt/bin/nerdr"
cp "$NERDR/target/debug/nerdr" "$NERDR/target/debug/nerdr-core" "$NERDR/target/debug/nerdr-tui" "$T/hjem/bin/"
cp -R "$T/pakke/nerdr.app" "$T/hjem/Applications/"
avinstaller
ls -A "$T/hjem/bin" "$T/hjem/Applications" | sed "s|$T|T|"

echo "=== uten nerdr sier avinstaller fra ==="
nytt_hjem
avinstaller

echo "=== installer rører ikke en skill i ~/.claude/skills/nerdr ==="
nytt_hjem .claude/skills/nerdr
echo min > "$T/hjem/.claude/skills/nerdr/SKILL.md"
installer >/dev/null
ls -A "$T/hjem/.claude/skills/nerdr"

echo "=== avinstaller fjerner en skill installer.sh i 0.14 la, og lar en egen og en lenke stå ==="
nytt_hjem .claude/skills/nerdr
echo gammel > "$T/hjem/.claude/skills/nerdr/SKILL.md"
: > "$T/hjem/.claude/skills/nerdr/.installert-av-nerdr"
avinstaller | grep -i skill
ls "$T/hjem/.claude/skills"
nytt_hjem .claude/skills/nerdr
echo min > "$T/hjem/.claude/skills/nerdr/SKILL.md"
avinstaller | grep -i skill
ls "$T/hjem/.claude/skills/nerdr"
nytt_hjem .claude/skills
ln -s /et/annet/sted "$T/hjem/.claude/skills/nerdr"
avinstaller | grep -i skill | sed "s|$T|T|"

rm -rf "$T"
