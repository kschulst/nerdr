#!/bin/sh
# Lager nerdr.app av nerdr-app og nerdr-core i en byggmappe, med kjernen ved
# siden av appen, der appen leter først.
#
#   scripts/pakk-app.sh [byggmappe] [app]    # target/release og target/nerdr.app
#
# Bygg først: cargo build --release -p nerdr-core -p nerdr-app
set -eu
rot=$(cd "$(dirname "$0")/.." && pwd)
bygg=${1:-$rot/target/release}
app=${2:-$rot/target/nerdr.app}
versjon=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$rot/Cargo.toml" | head -n 1)

for program in nerdr-app nerdr-core; do
  if [ ! -x "$bygg/$program" ]; then
    echo "nerdr: $bygg/$program finnes ikke. Bygg med cargo build --release -p nerdr-core -p nerdr-app." >&2
    exit 1
  fi
done

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bygg/nerdr-app" "$bygg/nerdr-core" "$app/Contents/MacOS/"
# Fonten er bygget inn i nerdr-app, og lisensen krever at teksten følger med.
cp "$rot/app/fonts/OFL.txt" "$app/Contents/Resources/JetBrainsMono-OFL.txt"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>nerdr</string>
  <key>CFBundleDisplayName</key><string>nerdr</string>
  <key>CFBundleIdentifier</key><string>io.github.nicolayro.nerdr</string>
  <key>CFBundleExecutable</key><string>nerdr-app</string>
  <key>CFBundleIconFile</key><string>nerdr</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$versjon</string>
  <key>CFBundleVersion</key><string>$versjon</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

ikoner=$(mktemp -d)/nerdr.iconset
mkdir -p "$ikoner"
for s in 16 32 128 256 512; do
  sips -z $s $s "$rot/app/ikon.png" --out "$ikoner/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$rot/app/ikon.png" --out "$ikoner/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ikoner" -o "$app/Contents/Resources/nerdr.icns"
rm -rf "$(dirname "$ikoner")"

# Uten signatur starter den ikke på Apple Silicon, og signaturen må dekke alt
# som er lagt i bundelen.
codesign --force --deep --sign - "$app"
echo "Laget $app ($versjon)."
