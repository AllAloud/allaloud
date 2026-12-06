#!/bin/bash
# Isolated hosted test; never use a founder machine or any non-fixture target.
set -euo pipefail
test "$(uname -m)" = arm64
mode="$1"
case "$mode" in
  full|demand-revision) test "$#" -eq 1; cargo build -p okur-lab --bin doc-p01-macos-fixture ;;
  exit-only) test "$#" -eq 1 ;;
  scalar-command|scalar-revision)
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
if [[ "$mode" == scalar-command || "$mode" == scalar-revision ]]; then
  journal=scalar-revision
  open -n dist/AllAloudValidation.app --args --typed-scalar-revision-directory "$scratch" --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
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
elif [[ "$mode" == scalar-command || "$mode" == scalar-revision ]]; then
  if [[ "$mode" == scalar-command ]]; then
    case_name=native_macos_typed_scalar_command
  else
    case_name=native_macos_typed_scalar_revision_revoked
  fi
  ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" "$2" --ignored --exact "command_admission::tests::macos_native_command_review::$case_name" --nocapture
else
  ALLALOUD_DOC_P01_FIXTURE_MODE="$mode" ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" target/debug/doc-p01-macos-fixture
fi
trap - EXIT
cleanup 0
