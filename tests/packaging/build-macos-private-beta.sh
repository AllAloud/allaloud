#!/bin/bash
# Private-beta candidate build/verify for macOS Apple Silicon (AllAloud.app).
# Never launches the app, requests permissions, or modifies user profiles.
set -euo pipefail
if [[ "$(uname -s)" != Darwin ]]; then
  echo "The native macOS SDK and signing tools are required." >&2
  exit 77
fi
if [[ $# -ne 4 ]]; then
  echo "Usage: $0 QUALIFIED_HELPER EXPECTED_SHA256 NEW_STAGE_DIR NEW_ARCHIVE.zip" >&2
  exit 2
fi
binary="$1"; expected="$2"; stage="$3"; archive="$4"
root="$(cd "$(dirname "$0")/../.." && pwd -P)"
python="${PYTHON:-python3}"
manifest="$root/tests/packaging/qualification.py"
if [[ ! -f "$binary" || -L "$binary" || ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
  echo "Expected a regular qualified helper and its exact lowercase SHA-256." >&2
  exit 2
fi
[[ "$(basename "$binary")" == allaloud-macos-ui ]]
[[ "$(shasum -a 256 "$binary" | cut -d ' ' -f 1)" == "$expected" ]]
[[ "$(lipo -archs "$binary")" == arm64 ]]
[[ "$(uname -m)" == arm64 ]]
[[ -z "$(git -C "$root" status --porcelain --untracked-files=no)" ]]
source="$(git -C "$root" rev-parse HEAD)"
[[ "$source" =~ ^[0-9a-f]{40}$ ]]
[[ ! -e "$stage" && ! -L "$stage" && ! -e "$archive" && ! -L "$archive" ]]
umask 077
mkdir "$stage"
stage="$(cd "$stage" && pwd -P)"
archive="$(cd "$(dirname "$archive")" && pwd -P)/$(basename "$archive")"
case "$archive" in "$stage"/*) echo "Archive must be outside stage." >&2; exit 2;; esac

app="$stage/AllAloud.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
execdir="$app/Contents/MacOS"
resources="$app/Contents/Resources"
cp "$binary" "$execdir/allaloud-macos-ui"
chmod 755 "$execdir/allaloud-macos-ui"
[[ "$(shasum -a 256 "$execdir/allaloud-macos-ui" | cut -d ' ' -f 1)" == "$expected" ]]
xcrun clang -arch arm64 -Wall -Wextra -Werror "$root/tests/packaging/macos-beta-launcher.c" -o "$execdir/AllAloud"
[[ "$(lipo -archs "$execdir/AllAloud")" == arm64 ]]

cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>org.allaloud.private-beta</string>
<key>CFBundleName</key><string>AllAloud</string>
<key>CFBundleDisplayName</key><string>AllAloud</string>
<key>CFBundleExecutable</key><string>AllAloud</string>
<key>CFBundleIconFile</key><string>AllAloud.icns</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0-beta.1</string>
<key>LSArchitecturePriority</key><array><string>arm64</string></array>
<key>LSRequiresNativeExecution</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

iconset="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-beta-icon.XXXXXX")"
trap 'rm -rf "$iconset"' EXIT
mkdir "$iconset/AllAloud.iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$root/assets/allaloud-mark.png" \
    --out "$iconset/AllAloud.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$root/assets/allaloud-mark.png" \
    --out "$iconset/AllAloud.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset/AllAloud.iconset" -o "$resources/AllAloud.icns"
test -s "$resources/AllAloud.icns"

"$python" "$manifest" notices "$resources"
cp "$root/tests/packaging/MACOS-BETA-READ-ME-FIRST.txt" "$stage/READ-ME-FIRST.txt"
cp "$root/docs/allaloud/closed-beta-onboarding-guide.txt" "$stage/ONBOARDING-GUIDE.txt"
cp "$root/docs/allaloud/closed-beta-acceptance-ledger-20261229.md" "$stage/QUALIFICATION.md"

codesign --force --sign - "$execdir/allaloud-macos-ui"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
signed="$(shasum -a 256 "$execdir/allaloud-macos-ui" | cut -d ' ' -f 1)"

"$python" - "$stage" "$source" "$expected" "$signed" <<'PY'
import json, sys
from pathlib import Path
stage, source, expected, signed = sys.argv[1:]
stage = Path(stage)
(stage / "SOURCE_COMMIT").write_text(source + "\n", encoding="ascii")
(stage / "BUILD.json").write_text(json.dumps({
    "purpose": "private-beta-candidate-not-public-release",
    "platform": "macos",
    "architecture": "arm64",
    "source_commit": source,
    "entry_point": "AllAloud.app/Contents/MacOS/AllAloud -> allaloud-macos-ui --control-center",
    "default_reader_state": "off-until-user-starts",
    "input_binary_sha256": expected,
    "signed_helper_sha256": signed,
    "bundle_identity": "org.allaloud.private-beta",
    "signing": "ad hoc, not Developer ID signed or notarized (requires owner credentials)",
    "native_activation_performed": False,
}, indent=2) + "\n", encoding="utf-8")
PY

"$python" "$manifest" seal "$stage"
[[ ! -e "$archive" && ! -L "$archive" ]]
ditto -c -k --keepParent "$stage" "$archive"
verifyroot="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-beta-verify.XXXXXX")"
trap 'rm -rf "$iconset" "$verifyroot"' EXIT
ditto -x -k "$archive" "$verifyroot"
extracted="$verifyroot/$(basename "$stage")"
"$python" "$manifest" verify "$extracted"
codesign --verify --strict --deep "$extracted/AllAloud.app"
shasum -a 256 "$archive"
