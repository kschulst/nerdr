#!/bin/sh
# Lager «nerdr dev.app» i ~/Applications, som starter release-bygget av nerdr-app i
# dette repoet. Appen er et script rundt bygget, så et nytt bygg er med neste gang
# den startes.
#
#   scripts/app-dev.sh [logo.png]    # 1024×1024, ellers app/ikon.png
#
# NERDR_CORE_SESSION velger kjernen appen kobler seg til, ellers default. Kjører
# ikke kjernen, starter appen den med nerdr-core ved siden av seg.
#
# NERDR_APP_NAVN gir en app ved siden av «nerdr dev», for et bygg i et worktree:
#   NERDR_APP_NAVN="nerdr jetdiff" scripts/app-dev.sh
#
# Bygg først: cargo build --release -p nerdr-core -p nerdr-app
set -e
rot=$(cd "$(dirname "$0")/.." && pwd)
logo=${1:-$rot/app/ikon.png}
kjerne=${NERDR_CORE_SESSION:-default}
navn=${NERDR_APP_NAVN:-nerdr dev}
id=nerdr.$(printf %s "$navn" | sed 's/^nerdr[ -]*//' | tr -c 'a-zA-Z0-9\n' '-')
app="$HOME/Applications/$navn.app"
program="$rot/target/release/nerdr-app"

[ -x "$program" ] || echo "$navn: $program finnes ikke ennå. Bygg med cargo build --release -p nerdr-core -p nerdr-app." >&2

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$navn</string>
  <key>CFBundleIdentifier</key><string>io.github.nicolayro.$id</string>
  <key>CFBundleExecutable</key><string>nerdr</string>
  <key>CFBundleIconFile</key><string>nerdr</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# Miljøet fra skalloppsettet leser appen selv, så vinduet ikke venter på det. Den
# startes i hjemmemappa i stedet for /.
cat > "$app/Contents/MacOS/nerdr" <<EOF
#!/bin/sh
cd ~ && exec env -u NERDR_CORE -u NERDR_CORE_SOCKET NERDR_CORE_SESSION=$kjerne NERDR_APP_BUNDLE="$app" "$program" "\$@"
EOF
chmod +x "$app/Contents/MacOS/nerdr"

ikoner=$(mktemp -d)/nerdr.iconset
mkdir -p "$ikoner"
for s in 16 32 128 256 512; do
  sips -z $s $s "$logo" --out "$ikoner/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$logo" --out "$ikoner/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ikoner" -o "$app/Contents/Resources/nerdr.icns"
rm -rf "$(dirname "$ikoner")"

# Finder og Dock husker ikonet til en app de har sett, til den registreres på nytt.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
touch "$app"
echo "Laget $app mot kjernen $kjerne. Start med: open -a \"$navn\""
