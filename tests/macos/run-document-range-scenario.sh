#!/bin/bash
# Independent synthetic provider only. No production document transport.
set -euo pipefail
base="$(cd -- "${1:-dist/allaloud-macos-arm64}" && pwd -P)"
app="$base/AllAloudValidation.app"
probe="$base/macos-lab"
test -x "$probe"
test -d "$app"
"$probe" --preflight || exit $?
scratch="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-doc-range.XXXXXX")"
trap 'touch "$scratch/exit"; sleep 0.3; rm -rf "$scratch"' EXIT
open -n "$app" --args --document-range-fixture --ready-file "$scratch/ready" --recovery-exit-file "$scratch/exit" --document-mutation-directory "$scratch"
for i in {1..100}; do
  if test -s "$scratch/ready"; then break; fi
  sleep 0.1
done
test -s "$scratch/ready"
pid="$(cat "$scratch/ready")"
[[ "$pid" =~ ^[0-9]+$ ]]
"$probe" --fixture-document-ranges "$pid" "$scratch"
