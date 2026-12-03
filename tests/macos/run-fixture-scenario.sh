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
# Launch via LaunchServices, not a bare executable. Use a private PID
# handshake from the new fixture instance and never kill by name.
scratch="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-fixture.XXXXXX")"
trap 'rm -rf "$scratch"' EXIT
ready="$scratch/ready"
effect="$scratch/effect"
open -n "$app" --args --scenario --ready-file "$ready" --effect-file "$effect"
for i in {1..50}; do
  if test -s "$ready"; then break; fi
  sleep 0.1
done
if ! test -s "$ready"; then
  printf '%s\n' '{"event":"fixture_launch","ready":false}'
  exit 1
fi
pid="$(cat "$ready")"
if ! [[ "$pid" =~ ^[0-9]+$ ]]; then
  echo 'Invalid fixture PID handshake' >&2
  exit 1
fi
printf '%s\n' '{"event":"fixture_launch","ready":true}'
"$probe" --fixture-pid "$pid" --require-scenario
# Independent AppKit action handler, not merely the reader's AX receipt.
if ! test -f "$effect" || test "$(cat "$effect")" != checkbox-on; then
  printf '%s\n' '{"event":"fixture_action_journal","passed":false}'
  exit 1
fi
printf '%s\n' '{"event":"fixture_action_journal","passed":true}'
