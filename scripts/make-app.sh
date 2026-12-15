#!/bin/bash
# Builds target/NanoVNA.app: a double-clickable Mac app (no Terminal window).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --bin nanovna-gui
APP=target/NanoVNA.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/nanovna-gui "$APP/Contents/MacOS/NanoVNA"

ICONSET=$(mktemp -d)/NanoVNA.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  python3 -I scripts/make-icon.py "$ICONSET/icon_${s}x${s}.png" $s
  python3 -I scripts/make-icon.py "$ICONSET/icon_${s}x${s}@2x.png" $((s * 2))
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/NanoVNA.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>NanoVNA</string>
  <key>CFBundleDisplayName</key><string>NanoVNA</string>
  <key>CFBundleIdentifier</key><string>se.local.nanovna-rs</string>
  <key>CFBundleExecutable</key><string>NanoVNA</string>
  <key>CFBundleIconFile</key><string>NanoVNA</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
</dict></plist>
PLIST

codesign --force --deep -s - "$APP" >/dev/null 2>&1 || true
echo "Built $APP"
