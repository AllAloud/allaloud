#!/bin/bash
# Hosted synthetic fixture only; the actual shared host runs with no audio.
set -euo pipefail
base="$(cd -- "${1:-dist/allaloud-macos-arm64}" && pwd -P)"
app="$base/AllAloudValidation.app"
reader="$base/AllAloudPilot.app/Contents/MacOS/allaloud"
receipt_only=0
structure_demand=0
if [[ "$#" == 2 && "$2" == --structure-demand ]]; then
  receipt_only=1
  structure_demand=1
  probe="$base/macos-lab"
  test -x "$probe"
elif [[ "$#" == 2 && "$2" == --receipt-only ]]; then
  receipt_only=1
  probe="$base/macos-lab"
  test -x "$probe"
elif [[ "$#" -le 1 ]]; then
  test -x "$reader"
else
  exit 2
fi
test -d "$app"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-typed-focus.XXXXXX")"
launched=0
cleanup() {
  local original_status="$1" pid
  if [[ "$launched" == 1 ]]; then
    touch "$scratch/exit-fixture"
    if ! test -s "$scratch/ready"; then
      echo "Fixture process identity unconfirmed; exit signal retained: $scratch" >&2
      return 1
    fi
    pid="$(cat "$scratch/ready")"
    if [[ ! "$pid" =~ ^[1-9][0-9]*$ ]]; then
      echo "Invalid original fixture PID; exit signal retained: $scratch" >&2
      return 1
    fi
    for i in {1..100}; do
      if ! kill -0 "$pid" 2>/dev/null; then break; fi
      sleep 0.1
    done
    if kill -0 "$pid" 2>/dev/null ||
       ! test -s "$scratch/exit-observed" || [[ "$(cat "$scratch/exit-observed")" != "$pid" ]] ||
       ! test -s "$scratch/terminating" || [[ "$(cat "$scratch/terminating")" != "$pid" ]]; then
      echo "Cooperative fixture self-exit not confirmed; exit signal retained: $scratch" >&2
      return 1
    fi
    printf '%s\n' '{"event":"typed_fixture_provider_exit","cooperative":true,"process_gone":true}'
  fi
  rm -rf "$scratch"
  return "$original_status"
}
trap 'status=$?; trap - EXIT; cleanup "$status"; exit $?' EXIT
if [[ "$receipt_only" == 1 ]]; then
  "$probe" --preflight
  launched=1
  if [[ "$structure_demand" == 1 ]]; then
    open -n "$app" --args --document-structure-fixture --document-structure-demand --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit-fixture"
  else
    open -n "$app" --args --recovery-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit-fixture" --typed-focus-switch-file "$scratch/switch" --typed-focus-switch-trigger "$scratch/trigger"
  fi
else
  if ! "$reader" doctor > "$scratch/doctor" 2>&1; then
    cat "$scratch/doctor" >&2
    printf '%s\n' '{"status":"permission-blocked","permission":"accessibility"}'
    exit 77
  fi
  if grep -Fq 'Input Monitoring: not granted' "$scratch/doctor"; then
    printf '%s\n' '{"status":"permission-blocked","permission":"input-monitoring"}'
    exit 77
  fi
  launched=1
  open -n "$app" --args --recovery-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit-fixture" --typed-focus-switch-file "$scratch/switch"
fi
for i in {1..50}; do
  if test -s "$scratch/ready"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
if [[ "$structure_demand" == 1 ]]; then
  status=0
  "$probe" --fixture-structure-demand "$pid" "$scratch" > "$scratch/reader" 2>&1 || status=$?
  cat "$scratch/reader"
  if [[ "$status" != 0 ]]; then exit "$status"; fi
  grep -F '{"event":"native_structure_demand","status":"PASS",' "$scratch/reader"
  test "$(cat "$scratch/structure-revised")" = "$pid"
  exit 0
fi
if [[ "$receipt_only" == 1 ]]; then
  "$probe" --fixture-structural-receipt "$pid" "$scratch" > "$scratch/reader" 2>&1 || { cat "$scratch/reader" >&2; exit 1; }
  cat "$scratch/reader"
  grep -F '{"event":"native_structure_receipt","status":"PASS",' "$scratch/reader"
  test "$(cat "$scratch/switch")" = checkbox
  exit 0
fi
status=0
ALLALOUD_MAC_TYPED_FIXTURE_PID="$pid" "$reader" run --engine no-speech   --settings "$scratch/settings" > "$scratch/reader" 2>&1 || status=$?
cat "$scratch/reader" >&2
test "$status" -eq 0
grep -F '{"event":"typed_fixture_ingress","passed":true,' "$scratch/reader"
grep -F '{"event":"typed_fixture_scalar_queries","passed":true,' "$scratch/reader"
grep -F '"content_free_structure":true' "$scratch/reader"
grep -F '{"event":"typed_fixture_owner_join","joined":true}' "$scratch/reader"
test "$(cat "$scratch/switch")" = checkbox
printf '%s\n' '{"event":"typed_fixture_switch_journal","passed":true}'
