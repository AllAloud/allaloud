#!/bin/bash
# Build only; never launch, request permission or change accessibility settings.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
  printf '%s\n' 'Synthetic fixture requires the macOS SDK.' >&2
  exit 77
fi
root="$(cd "$(dirname "$0")/../.." && pwd)"
dest="$root/dist/AllAloudValidation.app"
if [[ $# -gt 0 ]]; then dest="$1"; fi
mkdir -p "$dest/Contents/MacOS"
cat > "$dest/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.allaloud.validation</string>
<key>CFBundleName</key><string>AllAloudValidation</string>
<key>CFBundleExecutable</key><string>AllAloudValidation</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1</string>
</dict></plist>
PLIST
xcrun clang -arch arm64 -fobjc-arc -Wall -Wextra -framework AppKit \
  "$root/tests/macos/Fixture.m" -o "$dest/Contents/MacOS/AllAloudValidation"
codesign --force --sign - "$dest"
codesign --verify --strict "$dest"
test "$(lipo -archs "$dest/Contents/MacOS/AllAloudValidation")" = arm64
printf '%s\n' "$dest"
