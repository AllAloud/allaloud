#!/bin/bash
# Explicit fixture-only automation. No global key posting, no permission changes.
set -euo pipefail
base="${1:-dist/allaloud-macos-arm64}"
app="$base/AllAloudValidation.app"
probe="$base/macos-lab"
reader="$base/allaloud"
test -x "$probe"
test -x "$reader"
test -d "$app"
set +e
"$probe" --preflight
status=$?
set -e
case "$status" in
  0) ;;
  77) printf '%s\n' '{"status":"permission-blocked","permission":"accessibility"}'; exit 77 ;;
  *) exit "$status" ;;
esac
# Direct child PID avoids identifying or killing any pre-existing fixture.
"$app/Contents/MacOS/AllAloudValidation" --scenario >&2 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
sleep 0.8
kill -0 "$pid"
"$probe" --fixture-pid "$pid" --require-scenario
