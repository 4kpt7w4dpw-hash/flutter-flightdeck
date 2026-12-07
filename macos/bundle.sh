#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
cargo build --locked --release
app="dist/Flutter Flightdeck.app"
mkdir -p "$app/Contents/MacOS"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/flutter-workbench" "$app/Contents/MacOS/flutter-workbench"
install -m 644 macos/Info.plist "$app/Contents/Info.plist"
/usr/bin/plutil -lint "$app/Contents/Info.plist"
/usr/bin/codesign --force --sign - "$app"
/usr/bin/codesign --verify --strict "$app"
printf '%s\n' "$PWD/$app"
