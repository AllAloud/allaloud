#!/bin/bash
# Isolated hosted test; never use a founder machine or any non-fixture target.
set -euo pipefail
test "$(uname -m)" = arm64
mode="$1"
case "$mode" in
  full|demand-revision|exit-only) ;;
  *) exit 2 ;;
esac
if [[ "$mode" != exit-only ]]; then
  cargo build -p okur-lab --bin doc-p01-macos-fixture
fi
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
      for phase in revision-started revision-returned exit-observed terminating run-returned autonomous-exit; do
        if test -f "$scratch/$phase" && [[ "$(cat "$scratch/$phase")" == "$pid" ]]; then
          printf 'fixture_lifecycle phase=%s observed=true\n' "$phase"
        else
          printf 'fixture_lifecycle phase=%s observed=false\n' "$phase"
        fi
      done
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
if [[ "$mode" == demand-revision ]]; then
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-revision-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
else
  open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
fi
for i in {1..100}; do
  if test -s "$scratch/ready" && test -s "$scratch/revision"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
test -s "$scratch/revision"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
if [[ "$mode" == exit-only ]]; then
  echo 'fixture_lifecycle isolated_exit_only=true'
else
  ALLALOUD_DOC_P01_FIXTURE_MODE="$mode" ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" target/debug/doc-p01-macos-fixture
fi
trap - EXIT
cleanup 0
