#!/bin/sh
# Installerer nerdr og nerdr-core fra en release på GitHub, og appen: nerdr.app
# i ~/Applications på macOS, nerdr-app ved siden av nerdr og en oppføring i
# appmenyen på Linux. Kjør på nytt for å oppdatere.
#
#   NERDR_VERSJON  en bestemt versjon, som v0.1.0, ellers den siste
#   NERDR_BIN      mappa de legges i, ellers der nerdr ligger fra før, eller
#                  den første av ~/opt/bin, ~/bin og ~/.local/bin som står i
#                  PATH, eller som finnes
set -eu

REPO=nicolayro/nerdr
# Kan pekes et annet sted, som et speil eller en mappe i en test.
URL=${NERDR_URL:-https://github.com/$REPO/releases}

bygg_selv() {
  echo "Bygg den selv med Rust og Zig, se «Bygge fra kildekoden» i" >&2
  echo "  https://github.com/$REPO#bygge-fra-kildekoden" >&2
  exit 1
}

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64) maal=aarch64-apple-darwin ;;
  Darwin-x86_64) maal=x86_64-apple-darwin ;;
  Linux-x86_64) maal=x86_64-unknown-linux-gnu ;;
  Linux-aarch64 | Linux-arm64) maal=aarch64-unknown-linux-gnu ;;
  *)
    echo "nerdr: det finnes ingen ferdig binær for $(uname -s) $(uname -m)." >&2
    bygg_selv
    ;;
esac

bin=
if [ -n "${NERDR_BIN:-}" ]; then
  bin=$NERDR_BIN
else
  # En oppdatering skal erstatte den som er der, ikke legge en til ved siden av.
  for mappe in "$HOME/opt/bin" "$HOME/bin" "$HOME/.local/bin"; do
    if [ -f "$mappe/nerdr" ] && [ ! -L "$mappe/nerdr" ]; then bin=$mappe; break; fi
  done
  if [ -z "$bin" ]; then
    for mappe in "$HOME/opt/bin" "$HOME/bin" "$HOME/.local/bin"; do
      case ":$PATH:" in *":$mappe:"*) bin=$mappe; break ;; esac
    done
  fi
  if [ -z "$bin" ]; then
    for mappe in "$HOME/opt/bin" "$HOME/bin" "$HOME/.local/bin"; do
      bin=$mappe
      [ -d "$mappe" ] && break
    done
  fi
fi

linux=
[ "$(uname -s)" = Linux ] && linux=1
programmer="nerdr-core nerdr-tui nerdr"
[ -n "$linux" ] && programmer="nerdr-app $programmer"

for program in $programmer; do
  if [ -L "$bin/$program" ]; then
    echo "nerdr: $bin/$program er en lenke til $(readlink "$bin/$program"), så $program er installert på en annen måte." >&2
    echo "Sett NERDR_BIN for å installere et annet sted." >&2
    exit 1
  fi
done

if [ -n "${NERDR_VERSJON:-}" ]; then
  kilde=$URL/download/$NERDR_VERSJON
else
  kilde=$URL/latest/download
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pakke=nerdr-$maal.tar.gz
for fil in "$pakke" "$pakke.sha256"; do
  if ! curl -fsSL -o "$tmp/$fil" "$kilde/$fil"; then
    echo "nerdr: fant ikke $fil i ${NERDR_VERSJON:-siste release}." >&2
    bygg_selv
  fi
done

if command -v shasum >/dev/null; then sjekk="shasum -a 256 -c"; else sjekk="sha256sum -c"; fi
if ! (cd "$tmp" && $sjekk "$pakke.sha256" >/dev/null 2>&1); then
  echo "nerdr: sjekksummen til $pakke stemmer ikke, så ingenting er installert." >&2
  exit 1
fi

# Pakket ut ved siden av og flyttet på plass, så en nerdr eller kjerne som
# kjører, ikke skrives over mens den er i bruk.
versjon() {
  [ -x "$1" ] && "$1" --version </dev/null 2>/dev/null | awk '{ print $2 }'
}
gammel=$(versjon "$bin/nerdr" || true)
mkdir -p "$bin"
tar -xzf "$tmp/$pakke" -C "$tmp"
# Eldre releaser har TUI-et inne i nerdr.
tui=
if [ -f "$tmp/nerdr-tui" ]; then tui=nerdr-tui; fi
# nerdr sist, så en avbrutt installasjon ikke etterlater en ny nerdr med gammel kjerne.
for program in $programmer; do
  if [ "$program" = nerdr-tui ] && [ -z "$tui" ]; then continue; fi
  mv "$tmp/$program" "$bin/$program.ny"
  mv "$bin/$program.ny" "$bin/$program"
done
ny=$(versjon "$bin/nerdr")

apps=$HOME/Applications
app=$apps/nerdr.app
appen=
data=${XDG_DATA_HOME:-$HOME/.local/share}
if [ -n "$linux" ]; then
  # Exec må ha full sti, siden appmenyen ikke leser PATH fra skallet. Ikonet
  # blir bare funnet i mappene index.theme til hicolor lister, og 1024x1024 er
  # ikke blant dem. Eldre releaser har bare PNG-en.
  ikon=
  if [ -f "$tmp/nerdr.svg" ]; then
    ikon=scalable/apps/nerdr.svg
  elif [ -f "$tmp/nerdr.png" ]; then
    ikon=1024x1024/apps/nerdr.png
  fi
  if [ -n "$ikon" ]; then
    appen=1
    mkdir -p "$data/icons/hicolor/${ikon%/*}" "$data/applications"
    cp "$tmp/${ikon##*/}" "$data/icons/hicolor/$ikon"
    cat > "$data/applications/nerdr.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=nerdr
Comment=Claude-sesjoner
Exec=$bin/nerdr-app
Icon=nerdr
Terminal=false
Categories=Development;
DESKTOP
  else
    echo "nerdr: pakken har ikke ikonet, så nerdr er ikke lagt i appmenyen." >&2
  fi
elif [ ! -d "$tmp/nerdr.app" ]; then
  echo "nerdr: pakken har ingen nerdr.app, så appen er ikke installert." >&2
elif [ -L "$app" ]; then
  echo "nerdr: $app er en lenke til $(readlink "$app"), og er ikke rørt." >&2
else
  appen=1
  # Kopiert inn ved siden av først, så den gamle står til den nye er hel. En
  # app som kjører, fortsetter med filene den har åpne.
  mkdir -p "$apps"
  rm -rf "$apps/.nerdr.app.ny" "$apps/.nerdr.app.gammel"
  cp -R "$tmp/nerdr.app" "$apps/.nerdr.app.ny"
  [ -e "$app" ] && mv "$app" "$apps/.nerdr.app.gammel"
  mv "$apps/.nerdr.app.ny" "$app"
  rm -rf "$apps/.nerdr.app.gammel"
fi

vis() {
  case $1 in
    "$HOME"/*) echo "~${1#"$HOME"}" ;;
    *) echo "$1" ;;
  esac
}

echo
if [ -z "$gammel" ]; then
  echo "nerdr $ny er installert."
elif [ "$gammel" = "$ny" ]; then
  echo "nerdr $ny er installert på nytt."
else
  echo "nerdr er oppdatert fra $gammel til $ny."
fi
echo
printf '  %-12s %-16s %s\n' nerdr "$(vis "$bin")" "åpner appen, og nerdr --tui gir TUI-et"
printf '  %-12s %-16s %s\n' nerdr-core "$(vis "$bin")" "kjernen, som nerdr og appen starter selv"
if [ -n "$tui" ]; then
  printf '  %-12s %-16s %s\n' nerdr-tui "$(vis "$bin")" "TUI-et, som nerdr --tui starter"
fi
if [ -n "$appen" ]; then
  if [ -n "$linux" ]; then
    printf '  %-12s %-16s %s\n' nerdr.desktop "$(vis "$data/applications")" "nerdr i appmenyen"
  else
    printf '  %-12s %-16s %s\n' nerdr.app "$(vis "$apps")" "åpne nerdr fra Spotlight eller Finder"
  fi
fi

case ":$PATH:" in
  *":$bin:"*) ;;
  *)
    case ${SHELL##*/} in
      zsh) oppstart="~/.zshrc" ;;
      bash) oppstart="~/.bash_profile" ;;
      *) oppstart="skallets oppstartsfil" ;;
    esac
    echo
    echo "For å starte nerdr med «nerdr» i en terminal, legg $(vis "$bin") i PATH i $oppstart."
    echo "Til da: $(vis "$bin/nerdr")"
    ;;
esac

echo
echo "Avinstaller med:"
echo "  curl -fsSL $URL/latest/download/avinstaller.sh | sh"

