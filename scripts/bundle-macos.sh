#!/bin/sh
# Compila vkTERM 2 y arma dist/vkTERM 2.app (firma ad hoc). Con --install la copia a
# /Applications (sin tocar vkTERM.app, la 0.6, que tiene otro nombre e identificador).
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' apps/vkterm/Cargo.toml | head -1)
cargo +1.99.0 build --release -p vkterm -p vkterm-reaper
APP="dist/vkTERM 2.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/vkterm2 target/release/vkterm-reaper "$APP/Contents/MacOS/"
# Icono: del PNG de 1024 a .icns con las herramientas del sistema.
ICONSET=$(mktemp -d)/vkterm2.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s apps/vkterm/macos/icon-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d apps/vkterm/macos/icon-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/vkterm2.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>vkTERM 2</string>
  <key>CFBundleDisplayName</key><string>vkTERM 2</string>
  <key>CFBundleIdentifier</key><string>io.github.vk62001.vkterm2</string>
  <key>CFBundleExecutable</key><string>vkterm2</string>
  <key>CFBundleIconFile</key><string>vkterm2</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHumanReadableCopyright</key><string>GPL-3.0-or-later</string>
</dict>
</plist>
PLIST
codesign --force --deep -s - "$APP"
codesign --verify --deep "$APP"
echo "Hecho: $APP ($VERSION)"
if [ "${1:-}" = "--install" ]; then
  rm -rf "/Applications/vkTERM 2.app"
  cp -R "$APP" /Applications/
  echo "Instalada en /Applications/vkTERM 2.app"
fi
