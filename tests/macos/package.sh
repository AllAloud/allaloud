#!/bin/bash
# Development-only portable console package. No installer, no TCC modifications.
set -euo pipefail
test "$(uname -m)" = arm64
binary=target/release/okur
test -x "$binary"
test "$(lipo -archs "$binary")" = arm64
mkdir -p dist/allaloud-macos-arm64
cp "$binary" dist/allaloud-macos-arm64/allaloud
cp tests/macos/VALIDATION.md dist/allaloud-macos-arm64/README.md
cp LICENSE NOTICE dist/allaloud-macos-arm64/
cp crates/xa11y/LICENSE dist/allaloud-macos-arm64/LICENSE-xa11y
chmod 755 dist/allaloud-macos-arm64/allaloud
codesign --force --sign - dist/allaloud-macos-arm64/allaloud
codesign --verify --strict dist/allaloud-macos-arm64/allaloud
tar -C dist -czf dist/allaloud-macos-arm64.tar.gz allaloud-macos-arm64
tar -tzf dist/allaloud-macos-arm64.tar.gz
