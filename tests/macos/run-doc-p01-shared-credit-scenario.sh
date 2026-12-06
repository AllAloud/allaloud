#!/bin/bash
# Isolated hosted test; never use a founder machine or any non-fixture target.
set -euo pipefail
test "$(uname -m)" = arm64
mode="$1"
case "$mode" in
  full|full-lines|demand-revision|demand-lines|linked-rich|linked-revision|linked-scratch|linked-scratch-cancel) test "$#" -eq 1; cargo build --locked -p okur-lab --bin doc-p01-macos-fixture ;;
  exit-only) test "$#" -eq 1 ;;
  scalar-command|scalar-revision|scalar-stop)
    test "$#" -eq 2
    test "${GITHUB_ACTIONS:-}" = true
    test "${ALLALOUD_ISOLATED_MACOS_COMMAND:-}" = 1
    test -x "$2"
    ;;
  *) exit 2 ;;
esac
bash tests/macos/build-fixture.sh
scratch="$(mktemp -d /tmp/allaloud-credit-fixture.XXXXXX)"
cleanup() {
  local original_status="$1" pid phase state
  local failure=0
  touch "$scratch/exit" || failure=1
  if ! test -s "$scratch/ready"; then
    echo "Fixture process identity not confirmed; retaining exit signal" >&2
    failure=1
  else
    pid="$(cat "$scratch/ready")"
    if [[ "$pid" =~ ^[1-9][0-9]*$ ]]; then
      for i in {1..100}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.1
      done
      for phase in revision-started revision-returned scalar-revised exit-observed terminating run-returned autonomous-exit; do
        if test -f "$scratch/$phase" && [[ "$(cat "$scratch/$phase")" == "$pid" ]]; then
          printf 'fixture_lifecycle phase=%s observed=true\n' "$phase"
        else
          printf 'fixture_lifecycle phase=%s observed=false\n' "$phase"
        fi
      done
      # Provider measurements are bounded content-free diagnostic output.
      # Do not allow a missing or invalid record to replace the exit oracle.
      if [[ "$mode" == full || "$mode" == full-lines || "$mode" == demand-revision || "$mode" == demand-lines || "$mode" == exit-only ]]; then
        if ! python3 - "$scratch/provider-measurement.json" "$pid" "$mode" <<'PYMEASURE'
import json, math, sys
path, pid, mode = sys.argv[1:]
with open(path, "rb") as stream:
    raw = stream.read(4097)
assert len(raw) <= 4096, "oversized measurement record"
row = json.loads(raw)
assert row["event"] == "doc_p01_provider_measurement"
assert row["pid"] == int(pid)
assert row["layout"] == ("short-lines" if mode in ("full-lines", "demand-lines") else "long-line")
for key in ["elapsed_ms", "main_loop_ticks", "late_intervals_over_150ms", "max_main_loop_gap_ms", "final_gap_ms", "cpu_ms", "peak_rss_bytes"]:
    value = row[key]
    assert type(value) in (int, float) and math.isfinite(value) and value >= 0, key
assert row["late_intervals_over_150ms"] <= row["main_loop_ticks"]
assert row["max_main_loop_gap_ms"] >= row["final_gap_ms"]
assert type(row["rusage_available"]) is bool
print(json.dumps(row, sort_keys=True))
PYMEASURE
        then
          echo 'Provider measurement unavailable or invalid; not a provider responsiveness pass' >&2
          failure=1
        fi
      fi
      if kill -0 "$pid" 2>/dev/null; then
        state="$(ps -p "$pid" -o stat= 2>/dev/null || true)"
        printf 'Fixture self-exit not confirmed; process state=%s; retaining exit signal\n' "$state" >&2
        failure=1
      elif ! test -f "$scratch/exit-observed" || [[ "$(cat "$scratch/exit-observed")" != "$pid" ]] ||
           ! test -f "$scratch/terminating" || [[ "$(cat "$scratch/terminating")" != "$pid" ]]; then
        echo "Fixture process disappeared without cooperative exit receipts" >&2
        failure=1
      else
        echo 'fixture_lifecycle cooperative_exit=true process_gone=true'
      fi
    else
      echo "Invalid fixture PID; retaining exit signal" >&2
      failure=1
    fi
  fi
  if [[ "$failure" != 0 ]]; then
    mkdir -p diagnostics
    touch diagnostics/doc-p01-fixture-cleanup-blocked
    echo "Fixture cleanup failed; scratch retained: $scratch" >&2
    return 1
  fi
  rm -rf "$scratch"
  return "$original_status"
}
# Preserve body failure; cleanup must also independently pass.
trap 'status=$?; trap - EXIT; cleanup "$status"; exit $?' EXIT
journal=revision
if [[ "$mode" == scalar-command || "$mode" == scalar-revision || "$mode" == scalar-stop ]]; then
  journal=scalar-revision
  open -n dist/AllAloudValidation.app --args --typed-scalar-revision-directory "$scratch" --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
elif [[ "$mode" == linked-revision ]]; then
  journal=rich-revision
  open -n dist/AllAloudValidation.app --args --document-linked-rich-fixture --document-linked-rich-revision --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
elif [[ "$mode" == linked-rich || "$mode" == linked-scratch || "$mode" == linked-scratch-cancel ]]; then
  journal=rich-revision
  open -n dist/AllAloudValidation.app --args --document-linked-rich-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
elif [[ "$mode" == full-lines ]]; then
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-short-lines --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
elif [[ "$mode" == demand-lines ]]; then
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-short-lines --document-credit-revision-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
elif [[ "$mode" == demand-revision ]]; then
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-revision-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
else
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
fi
for i in {1..100}; do
  if test -s "$scratch/ready" && test -s "$scratch/$journal"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
test -s "$scratch/$journal"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
if [[ "$mode" == exit-only ]]; then
  echo 'fixture_lifecycle isolated_exit_only=true'
elif [[ "$mode" == scalar-command || "$mode" == scalar-revision || "$mode" == scalar-stop ]]; then
  case "$mode" in
    scalar-command) case_name=native_macos_typed_scalar_command ;;
    scalar-revision) case_name=native_macos_typed_scalar_revision_revoked ;;
    scalar-stop) case_name=native_macos_typed_scalar_owner_stopped ;;
  esac
  ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" "$2" --ignored --exact "command_admission::tests::macos_native_command_review::$case_name" --nocapture
else
  ALLALOUD_DOC_P01_FIXTURE_MODE="$mode" ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" target/debug/doc-p01-macos-fixture
fi
trap - EXIT
cleanup 0
