#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
triple=aarch64-apple-darwin
cargo build --locked --release --target "$triple" --bin gitaa
mkdir -p dist target
stage=$(mktemp -d "$PWD/target/package.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
bundle="$stage/Gitaa.app"
mkdir -p "$bundle"/Contents/{MacOS,Resources}
install -m 755 "target/$triple/release/gitaa" "$bundle/Contents/MacOS/Gitaa"
install -m 644 resources/Info.plist "$bundle/Contents/Info.plist"
if [ ! -f target/Gitaa.icns ] || [ scripts/icon.swift -nt target/Gitaa.icns ]; then
  mkdir -p "$stage/Gitaa.iconset"
  xcrun swift scripts/icon.swift "$stage/Gitaa.iconset"
  iconutil -c icns "$stage/Gitaa.iconset" -o target/Gitaa.icns
fi
cp target/Gitaa.icns "$bundle/Contents/Resources/"
plutil -lint "$bundle/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$bundle"
codesign --verify --strict --verbose=2 "$bundle"
archive="$stage/Gitaa-arm64.zip"
ditto -c -k --keepParent "$bundle" "$archive"
# Validate the actual deliverable after extraction to a different path.
mkdir "$stage/unpacked"
ditto -x -k "$archive" "$stage/unpacked"
diff -r "$bundle" "$stage/unpacked/Gitaa.app"
python3 scripts/verify.py "$stage/unpacked/Gitaa.app" "$stage/report.json" "$archive"
if [ -e dist/Gitaa.app ]; then mv dist/Gitaa.app "$stage/previous.app"; fi
mv "$bundle" "$stage/report.json" "$stage/Gitaa-arm64.zip" dist/
echo "$PWD/dist/Gitaa.app"
