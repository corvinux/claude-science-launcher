#!/usr/bin/env bash
# Builds "Claude Science Launcher.app" and a .dmg from a (universal) macOS binary.
# Runs on macOS (codesign, hdiutil); used by .github/workflows/release.yml.
#
#   packaging/macos/build-app.sh <version> <binary> <output-dir>
#
# Without an Apple Developer ID the app is only ad-hoc signed (required on Apple silicon)
# and not notarized: Gatekeeper blocks the first start. See docs/distribution.md.
set -euo pipefail

version="$1" binary="$2" out="$3"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
name="Claude Science Launcher"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

app="$stage/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$binary" "$app/Contents/MacOS/claude-science-launcher"
cp "$here/claude-science-launcher.icns" "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>io.github.corvinux.claude-science-launcher</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>claude-science-launcher</string>
  <key>CFBundleIconFile</key><string>claude-science-launcher</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$app"
codesign --verify --verbose "$app"

mkdir -p "$out"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "$name" -srcfolder "$stage" -ov -format UDZO \
    "$out/claude-science-launcher-$version-macos-universal.dmg"
echo "built $out/claude-science-launcher-$version-macos-universal.dmg"
