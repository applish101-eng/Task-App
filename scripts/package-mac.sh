#!/bin/sh
# Package the native Sutra binary as a macOS .app bundle (and a .dmg
# when hdiutil is available). Run on a Mac after:
#   cargo build --release -p sutra-native
# Usage: scripts/package-mac.sh [path-to-binary]
set -eu

BIN="${1:-target/release/sutra-native}"
APP="target/release/Sutra.app"

if [ ! -f "$BIN" ]; then
    echo "binary not found: $BIN (build first: cargo build --release -p sutra-native)" >&2
    exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/sutra-native"
chmod +x "$APP/Contents/MacOS/sutra-native"
printf 'APPL????' > "$APP/Contents/PkgInfo"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Sutra</string>
    <key>CFBundleDisplayName</key>
    <string>Sutra</string>
    <key>CFBundleExecutable</key>
    <string>sutra-native</string>
    <key>CFBundleIdentifier</key>
    <string>app.sutra.native</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST

echo "Built $APP"
echo "Note: the bundle is unsigned. On first launch, right-click the app"
echo "and choose Open (Gatekeeper) — or sign/notarize for distribution."

if command -v hdiutil >/dev/null 2>&1; then
    DMG="target/release/Sutra-macOS.dmg"
    rm -f "$DMG"
    hdiutil create -volname Sutra -srcfolder "$APP" -ov -format UDZO "$DMG" >/dev/null
    echo "Built $DMG"
fi
