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
line="$scratch/line"
open -n "$app" --args --scenario --ready-file "$ready" --effect-file "$effect" --line-file "$line"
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
# Optional CI-only resource measurement. Keep application stderr separate
# from BSD time output; the measured process is the AX lab, not AppKit.
if test -n "${ALLALOUD_MAC_RESOURCE_LOG:-}"; then
  test "$(uname -s)" = Darwin
  /usr/bin/time -l /bin/bash -c 'exec "$@" 2>&3 3>&-' _ \
    "$probe" --fixture-pid "$pid" --require-scenario \
    3>&2 2>"$ALLALOUD_MAC_RESOURCE_LOG" | tee "$scratch/probe.jsonl"
else
  "$probe" --fixture-pid "$pid" --require-scenario | tee "$scratch/probe.jsonl"
fi
# Independent AppKit action handler, not merely the reader's AX receipt.
if ! test -f "$effect" || test "$(cat "$effect")" != checkbox-on; then
  printf '%s\n' '{"event":"fixture_action_journal","passed":false}'
  exit 1
fi
printf '%s\n' '{"event":"fixture_action_journal","passed":true}'
# The oracle is independently computed by AppKit layout, not by the reader.
if ! test -s "$line"; then
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"FAIL","reason":"fixture-no-wrapped-range"}'
  exit 1
fi
if grep -Fxq "$(sed -n '1p' "$line")" "$scratch/probe.jsonl"; then
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"PASS"}'
elif grep -Fxq '{"event":"wrapped_line_samples","samples":0}' "$scratch/probe.jsonl"; then
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"FAIL","reason":"fixture-caret-not-observed"}'
  exit 1
elif grep -Fxq "$(sed -n '2p' "$line")" "$scratch/probe.jsonl"; then
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"UNSUPPORTED","reason":"provider-returned-logical-line"}'
elif ! grep -q '"event":"wrapped_line",' "$scratch/probe.jsonl"; then
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"UNSUPPORTED","reason":"provider-no-visual-range"}'
else
  printf '%s\n' '{"event":"wrapped_line_oracle","status":"FAIL","reason":"range-did-not-match-layout-or-logical-line"}'
  exit 1
fi
