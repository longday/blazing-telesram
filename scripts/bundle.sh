#!/usr/bin/env bash
# Wraps the release binary into <target dir>/release/Blazing Telesram.app and prints the path of the
# executable inside it. macOS shows notifications only for an application bundle that has a bundle
# identifier and a signature; the cargo-linked binary is only "linker-signed", which the
# notification system rejects, so the bundle is signed ad-hoc after every copy.
#
# Build first: cargo build --locked --release -p blazing-telesram
# The target directory is the one cargo itself uses (CARGO_TARGET_DIR, build.target-dir or
# ./target), so this finds what run-mac.sh just built wherever it went.
set -euo pipefail

cd "$(dirname "$0")/.."

# The stored notification permission is keyed on this identifier: NEVER change it, or the system
# asks again.
readonly BUNDLE_ID="dev.blazing-telesram.desktop"
readonly NAME="Blazing Telesram"
readonly EXE="blazing-telesram"

if [[ "$(uname -s)" != Darwin ]]; then
  echo "bundle.sh supports macOS only" >&2
  exit 1
fi

# plutil reads the JSON of cargo metadata: no jq needed and nothing parsed by hand.
target_dir="$(cargo metadata --format-version 1 --no-deps --locked | plutil -extract target_directory raw -o - -)"

bin="$target_dir/release/$EXE"
if [[ ! -x "$bin" ]]; then
  echo "$bin not found: run cargo build --locked --release -p blazing-telesram first" >&2
  exit 1
fi

app="$target_dir/release/$NAME.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$bin" "$app/Contents/MacOS/$EXE"

# The four keys the notification system needs and nothing else (no LSUIElement: the app is a
# regular one).
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>$BUNDLE_ID</string>
  <key>CFBundleName</key>
  <string>$NAME</string>
  <key>CFBundleExecutable</key>
  <string>$EXE</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
PLIST

codesign -s - --force "$app" >&2

echo "$app/Contents/MacOS/$EXE"
