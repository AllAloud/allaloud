#!/usr/bin/env bash
# Launch AllAloud Linux Private Beta Control Center from an extracted portable
# qualification archive. Starts strictly OFF by default; installs nothing
# system-wide and creates no autostart services.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OKUR_BIN="$HERE/okur"
UI_BIN="$HERE/okur-ui"

if [ ! -x "$OKUR_BIN" ] || [ ! -x "$UI_BIN" ]; then
    echo "Refused: okur and okur-ui binaries must sit alongside this launcher." >&2
    exit 2
fi

if [ -f "$HERE/SHA256SUMS" ]; then
    (cd "$HERE" && sha256sum -c --quiet SHA256SUMS) || {
        echo "Refused: SHA256SUMS integrity verification failed. Do not run a tampered archive." >&2
        exit 2
    }
fi

if [ -n "${WAYLAND_DISPLAY:-}" ]; then
    echo "Notice: Wayland session detected ($WAYLAND_DISPLAY). Global keyboard interception fails closed on Wayland while ordinary input stays fail-open; use X11 for the supervised keyboard vertical slice." >&2
fi

exec "$OKUR_BIN" control-center "$@"
