#!/bin/bash
# Hosted synthetic acceptance only. Both fixtures terminate themselves.
set -euo pipefail
base="${1:-dist/allaloud-macos-arm64}"
app="$base/AllAloudValidation.app"
probe="$base/macos-lab"
test -x "$probe"
test -d "$app"
"$probe" --preflight || exit $?
scratch="$(mktemp -d "${TMPDIR:-/tmp}/allaloud-recovery.XXXXXX")"
trap 'rm -rf "$scratch"' EXIT
open -n "$app" --args --recovery-fixture --ready-file "$scratch/first-ready" --recovery-exit-file "$scratch/exit-first"
for i in {1..50}; do
  if test -s "$scratch/first-ready"; then break; fi
  sleep 0.1
done
test -s "$scratch/first-ready"
first_pid="$(cat "$scratch/first-ready")"
[[ "$first_pid" =~ ^[0-9]+$ ]]
"$probe" --fixture-recovery "$first_pid" "$scratch" &
lab_pid=$!
for i in {1..160}; do
  if test -s "$scratch/first-lost"; then break; fi
  if ! kill -0 "$lab_pid" 2>/dev/null; then break; fi
  sleep 0.1
done
launch_status=1
if test -s "$scratch/first-lost"; then
  # Independently verify that the first fixture PID no longer exists.
  # kill -0 only checks process existence; it never sends a signal.
  for i in {1..30}; do
    if ! kill -0 "$first_pid" 2>/dev/null; then break; fi
    sleep 0.1
  done
  if ! kill -0 "$first_pid" 2>/dev/null; then
    printf '%s\n' '{"event":"recovery_process_exit","passed":true}'
    if open -n "$app" --args --recovery-fixture --ready-file "$scratch/second-ready"; then
      launch_status=0
    fi
  else
    printf '%s\n' '{"event":"recovery_process_exit","passed":false}'
  fi
fi
# Always reap the lab before deleting its handshake files.
status=0
wait "$lab_pid" || status=$?
if test "$status" -ne 0; then exit "$status"; fi
test "$launch_status" -eq 0
