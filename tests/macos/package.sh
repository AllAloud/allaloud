#!/bin/bash
# Development-only portable console package. No installer, no TCC modifications.
set -euo pipefail
test "$(uname -m)" = arm64
binary=target/release/okur
test -x "$binary"
test "$(lipo -archs "$binary")" = arm64
mkdir -p dist/allaloud-macos-arm64
bundle=dist/allaloud-macos-arm64/AllAloudPilot.app
mkdir -p "$bundle/Contents/MacOS"
cp "$binary" "$bundle/Contents/MacOS/allaloud"
cp tests/macos/Pilot-Info.plist "$bundle/Contents/Info.plist"
plutil -lint "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
test "$(lipo -archs "$bundle/Contents/MacOS/allaloud")" = arm64
cp tests/macos/START-PILOT.command dist/allaloud-macos-arm64/
chmod 755 dist/allaloud-macos-arm64/START-PILOT.command
codesign -dv "$bundle" 2> dist/allaloud-macos-arm64/BUNDLE-IDENTITY.txt
cp "$binary" dist/allaloud-macos-arm64/allaloud
{ git rev-parse HEAD; sw_vers; uname -m; xcrun vtool -show-build "$binary"; } > dist/allaloud-macos-arm64/BUILD-INFO.txt
cp tests/macos/VALIDATION.md dist/allaloud-macos-arm64/README.md
if test -x target/release/macos-lab; then
  test "$(lipo -archs target/release/macos-lab)" = arm64
  cp target/release/macos-lab dist/allaloud-macos-arm64/
  codesign --force --sign - dist/allaloud-macos-arm64/macos-lab
  codesign --verify --strict dist/allaloud-macos-arm64/macos-lab
fi
if test -d dist/AllAloudValidation.app; then cp -R dist/AllAloudValidation.app dist/allaloud-macos-arm64/; fi
cp tests/macos/browser-fixture.html tests/macos/run-fixture-scenario.sh tests/macos/run-recovery-scenario.sh tests/macos/run-typed-focus-scenario.sh tests/macos/run-document-range-scenario.sh tests/macos/run-document-structure-scenario.sh dist/allaloud-macos-arm64/
cp LICENSE NOTICE dist/allaloud-macos-arm64/
cp docs/licenses/objc2-upstream-LICENSE.md dist/allaloud-macos-arm64/LICENSE-objc2-upstream.md
cp crates/xa11y/LICENSE dist/allaloud-macos-arm64/LICENSE-xa11y
chmod 755 dist/allaloud-macos-arm64/allaloud
codesign --force --sign - dist/allaloud-macos-arm64/allaloud
codesign --verify --strict dist/allaloud-macos-arm64/allaloud
tar -C dist -czf dist/allaloud-macos-arm64.tar.gz allaloud-macos-arm64
tar -tzf dist/allaloud-macos-arm64.tar.gz
