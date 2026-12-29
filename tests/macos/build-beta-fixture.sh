#!/bin/bash
# Build the non-focus-stealing owned synthetic macOS beta lab fixture.
set -euo pipefail
out="${1:-target/debug/AllAloudBetaFixture.app}"
mkdir -p "$out/Contents/MacOS"
cat > "$out/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.allaloud.beta-lab-fixture</string>
<key>CFBundleName</key><string>AllAloudBetaFixture</string>
<key>CFBundleExecutable</key><string>AllAloudBetaFixture</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
xcrun clang -arch arm64 -fobjc-arc -Wall -Wextra -Werror \
  -framework AppKit -framework Foundation \
  tests/macos/BetaLabFixture.m \
  -o "$out/Contents/MacOS/AllAloudBetaFixture"
codesign --force --sign - "$out"
echo "$out"
