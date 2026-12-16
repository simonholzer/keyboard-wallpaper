#!/bin/bash
# Builds "Keyboard Wallpaper.app" (Apple Silicon + Intel) and a zip of it.
# Needs macOS with Xcode or the Xcode command line tools.
set -euo pipefail
cd "$(dirname "$0")"
ARCHS=(--arch arm64 --arch x86_64)
swift build -c release "${ARCHS[@]}"
BIN="$(swift build -c release "${ARCHS[@]}" --show-bin-path)/KeyboardWallpaper"
APP="build/Keyboard Wallpaper.app"
rm -rf build
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/KeyboardWallpaper"
cp Info.plist "$APP/Contents/Info.plist"
codesign --force --deep --sign - "$APP"   # ad-hoc signature (no Apple developer account)
(cd build && ditto -c -k --keepParent "Keyboard Wallpaper.app" "Keyboard-Wallpaper-mac.zip")
echo "built: mac/$APP"
