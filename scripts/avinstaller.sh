#!/bin/sh
# Fjerner nerdr, nerdr-core, nerdr.app og skillen fra mappene installer.sh
# har brukt. nerdr lagrer ingenting annet enn innstillingene, som står igjen.
#
# Bare vanlige filer slettes. En lenke kan høre til en annen installasjon
# eller et eget bygg. Skillen fjernes bare hvis installer.sh i 0.14 la den der.
set -eu

nl='
'
fjernet=
merknader=
vis() {
  case $1 in
    "$HOME"/*) echo "~${1#"$HOME"}" ;;
    *) echo "$1" ;;
  esac
}
fjern() {
  rm -rf "$1"
  fjernet="$fjernet  $(vis "$1")$nl"
}
merk() {
  merknader="$merknader$1$nl"
}
lenke() {
  merk "$(vis "$1") er en lenke til $(readlink "$1"), og er ikke fjernet."
}

programmer="nerdr nerdr-core nerdr-tui"
[ "$(uname -s)" = Linux ] && programmer="$programmer nerdr-app"
for mappe in ${NERDR_BIN:+"$NERDR_BIN"} "$HOME/opt/bin" "$HOME/bin" "$HOME/.local/bin"; do
  for program in $programmer; do
    fil=$mappe/$program
    if [ -L "$fil" ]; then
      lenke "$fil"
    elif [ -f "$fil" ]; then
      fjern "$fil"
    fi
  done
done

app=$HOME/Applications/nerdr.app
if [ -L "$app" ]; then
  lenke "$app"
elif [ -f "$app/Contents/MacOS/nerdr-app" ]; then
  fjern "$app"
fi

if [ "$(uname -s)" = Linux ]; then
  delt=${XDG_DATA_HOME:-$HOME/.local/share}
  for fil in "$delt/applications/nerdr.desktop" "$delt/icons/hicolor/scalable/apps/nerdr.svg" \
    "$delt/icons/hicolor/1024x1024/apps/nerdr.png"; do
    if [ -f "$fil" ] && [ ! -L "$fil" ]; then fjern "$fil"; fi
  done
fi

skill=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/nerdr
if [ -L "$skill" ]; then
  lenke "$skill"
elif [ -f "$skill/.installert-av-nerdr" ]; then
  fjern "$skill"
elif [ -e "$skill" ]; then
  merk "$(vis "$skill") er ikke installert av nerdr, og er ikke fjernet."
fi

if [ -e "$HOME/.cargo/bin/nerdr" ]; then
  merk "Det finnes også en nerdr i ~/.cargo/bin. Er den installert med cargo, fjernes den med: cargo uninstall nerdr"
fi

if [ -n "$fjernet" ]; then
  printf 'nerdr er avinstallert. Fjernet:\n%s' "$fjernet"
else
  echo "Fant ingen nerdr i ~/opt/bin, ~/bin, ~/.local/bin eller ~/Applications."
fi
[ -z "$merknader" ] || printf '\n%s' "$merknader"

echo
echo "Står igjen:"
data=${XDG_DATA_HOME:-$HOME/.local/share}/nerdr
if [ -d "$data" ]; then
  printf '  %-22s %s\n' "$(vis "$data")" "innstillingene, som kan slettes"
fi
if [ -n "${NERDR_MAPPER:-}" ]; then
  printf '  %-22s %s\n' NERDR_MAPPER "i skallets oppstartsfil, om du vil fjerne den"
fi
printf '  %-22s %s\n' kjernene "de som er i gang, kjører med terminalene til du stopper dem"
