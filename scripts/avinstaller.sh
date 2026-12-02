#!/bin/sh
# Fjerner nerdr, nerdr-core, nerdr.app og skillen fra mappene installer.sh
# har brukt. nerdr lagrer ingenting annet enn innstillingene, som står igjen.
#
# Bare vanlige filer slettes. En lenke kan høre til en annen installasjon
# eller et eget bygg. Skillen fjernes bare hvis installer.sh i 0.14 la den der.
set -eu

funnet=
for mappe in ${NERDR_BIN:+"$NERDR_BIN"} "$HOME/opt/bin" "$HOME/bin" "$HOME/.local/bin"; do
  for program in nerdr nerdr-core; do
    fil=$mappe/$program
    if [ -L "$fil" ]; then
      echo "$fil er en lenke til $(readlink "$fil"), og er ikke fjernet."
      funnet=1
    elif [ -f "$fil" ]; then
      rm "$fil"
      echo "Fjernet $fil."
      funnet=1
    fi
  done
done

app=$HOME/Applications/nerdr.app
if [ -L "$app" ]; then
  echo "$app er en lenke til $(readlink "$app"), og er ikke fjernet."
  funnet=1
elif [ -f "$app/Contents/MacOS/nerdr-app" ]; then
  rm -rf "$app"
  echo "Fjernet $app."
  funnet=1
fi

skill=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/nerdr
if [ -L "$skill" ]; then
  echo "$skill er en lenke til $(readlink "$skill"), og er ikke fjernet."
elif [ -f "$skill/.installert-av-nerdr" ]; then
  rm -rf "$skill"
  echo "Fjernet $skill."
elif [ -e "$skill" ]; then
  echo "$skill er ikke installert av nerdr, og er ikke fjernet."
fi

[ -n "$funnet" ] || echo "Fant ingen nerdr i ~/opt/bin, ~/bin eller ~/.local/bin."
if [ -e "$HOME/.cargo/bin/nerdr" ]; then
  echo "Det finnes også en nerdr i ~/.cargo/bin. Er den installert med cargo, fjernes den med: cargo uninstall nerdr"
fi
if [ -n "${NERDR_MAPPER:-}" ]; then
  echo "NERDR_MAPPER er satt. Linja kan fjernes fra skallets oppstartsfil."
fi
echo "En kjerne som kjører, fortsetter til den stoppes, og terminalene i den med den."
