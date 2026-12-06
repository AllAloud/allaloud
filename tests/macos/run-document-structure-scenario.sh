#!/bin/bash
# Independent synthetic AX structure only. No production transport.
set -euo pipefail
if test "$#" -eq 0; then set -- dist/allaloud-macos-arm64; fi
base="$(cd -- "$1" && pwd -P)"
app="$base/AllAloudValidation.app"
probe="$base/macos-lab"
test -x "$probe"
test -d "$app"
"$probe" --preflight || exit $?
scratch="$(mktemp -d /tmp/allaloud-doc-structure.XXXXXX)"
cleanup() {
  touch "$scratch/exit"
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
open -n "$app" --args --document-structure-fixture --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit"
for i in {1..100}; do
  if test -s "$scratch/ready"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
"$probe" --fixture-document-structure "$pid"
