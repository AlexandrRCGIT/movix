#!/bin/bash
# Local test bundle. Uses the user's Homebrew libmpv, no distribution identity.
set -euo pipefail
cd "$(dirname "$0")/../../.."
test "$(uname -s)" = Darwin
cargo build --release --locked -p movex-native
dir="${CARGO_TARGET_DIR:-target}/release"
app="$dir/AnimeView Native.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$dir/movex-native" "$app/Contents/MacOS/AnimeView"
mkdir -p "$app/Contents/Resources/shaders"
cp -R apps/desktop/src-tauri/resources/shaders/anime4k "$app/Contents/Resources/shaders/"
cp apps/desktop/src-tauri/icons/icon.icns "$app/Contents/Resources/AnimeView.icns"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>AnimeView Native</string>
<key>CFBundleExecutable</key><string>AnimeView</string>
<key>CFBundleIdentifier</key><string>app.movex.native</string>
<key>CFBundleIconFile</key><string>AnimeView.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "$app"
