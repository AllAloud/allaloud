#!/bin/bash
# Isolated hosted test; never use a founder machine or any non-fixture target.
set -euo pipefail
test "$(uname -m)" = arm64
cargo test -p okur-runtime --lib doc_p01_ax_native_credit_fixture --no-run
bash tests/macos/build-fixture.sh
scratch="$(mktemp -d /tmp/allaloud-credit-fixture.XXXXXX)"
cleanup() {
  touch "$scratch/exit"
  if test -s "$scratch/ready"; then
    pid="$(cat "$scratch/ready")"
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
      for i in {1..100}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.1
      done
      if kill -0 "$pid" 2>/dev/null; then
        echo "Fixture self-exit not confirmed; retaining exit signal" >&2
        return 1
      fi
    fi
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
open -n dist/AllAloudValidation.app --args --document-range-fixture --document-credit-fixture-directory "$scratch" --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
for i in {1..100}; do
  if test -s "$scratch/ready" && test -s "$scratch/revision"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
test -s "$scratch/revision"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
ALLALOUD_DOC_P01_FIXTURE_PID="$pid" ALLALOUD_DOC_P01_FIXTURE_DIRECTORY="$scratch" cargo test -p okur-runtime --lib doc_p01_ax_native_credit_fixture -- --ignored --nocapture
trap - EXIT
cleanup
