#!/bin/bash
# Hosted synthetic fixture only; the actual shared host runs with no audio.
set -euo pipefail
base="$(cd -- "${1:-dist/allaloud-macos-arm64}" && pwd -P)"
app="$base/AllAloudValidation.app"
reader="$base/AllAloudPilot.app/Contents/MacOS/allaloud"
test -x "$reader"
test -d "$app"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-typed-focus.XXXXXX")"
cleanup() {
  touch "$scratch/exit-fixture"
  if test -s "$scratch/ready"; then
    pid="$(cat "$scratch/ready")"
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
      for i in {1..30}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.1
      done
    fi
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
if ! "$reader" doctor > "$scratch/doctor" 2>&1; then
  cat "$scratch/doctor" >&2
  printf '%s\n' '{"status":"permission-blocked","permission":"accessibility"}'
  exit 77
fi
if grep -Fq 'Input Monitoring: not granted' "$scratch/doctor"; then
  printf '%s\n' '{"status":"permission-blocked","permission":"input-monitoring"}'
  exit 77
fi
open -n "$app" --args --recovery-fixture --ready-file "$scratch/ready"   --recovery-exit-file "$scratch/exit-fixture" --typed-focus-switch-file "$scratch/switch"
for i in {1..50}; do
  if test -s "$scratch/ready"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
status=0
ALLALOUD_MAC_TYPED_FIXTURE_PID="$pid" "$reader" run --engine no-speech   --settings "$scratch/settings" > "$scratch/reader" 2>&1 || status=$?
cat "$scratch/reader" >&2
test "$status" -eq 0
grep -F '{"event":"typed_fixture_ingress","passed":true,' "$scratch/reader"
grep -F '{"event":"typed_fixture_scalar_queries","passed":true,' "$scratch/reader"
test "$(cat "$scratch/switch")" = checkbox
printf '%s\n' '{"event":"typed_fixture_switch_journal","passed":true}'
