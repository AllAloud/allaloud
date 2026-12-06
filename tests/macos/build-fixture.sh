#!/bin/bash
set -euo pipefail
dest="${1:-dist/AllAloudValidation.app}"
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
xcrun clang -arch arm64 -fobjc-arc -framework AppKit tests/macos/Fixture.m -o "$dest/Contents/MacOS/AllAloudValidation"
codesign --force --sign - "$dest"
codesign --verify --strict "$dest"
test "$(lipo -archs "$dest/Contents/MacOS/AllAloudValidation")" = arm64
