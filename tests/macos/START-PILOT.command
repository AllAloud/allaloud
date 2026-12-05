#!/bin/bash
# Explicit development launch. No permission grants or VoiceOver changes.
set -euo pipefail
base="$(cd -- "$(dirname -- "$0")" && pwd -P)"
binary="$base/AllAloudPilot.app/Contents/MacOS/allaloud"
test -x "$binary"
printf '%s\n' 'AllAloud experimental pilot. Keep your usual screen reader available.' \
  'No reader is activated until you explicitly choose to run.' \
  'Running read-only permission diagnostics:'
if ! "$binary" doctor; then
  printf '%s\n' 'Accessibility is unavailable. See README.md. No reader was started.'
  exit 1
fi
printf '%s\n' 'Passive migration build: no keyboard commands are intercepted. To stop, use Control+C in this Terminal.' \
  'Type START and press Return to start the passive pilot. Any other input cancels.'
IFS= read -r answer || exit 0
if test "$answer" != START; then exit 0; fi
exec "$binary" run --settings "$base/pilot-settings"
