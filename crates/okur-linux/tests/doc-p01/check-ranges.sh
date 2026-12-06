#!/usr/bin/env bash
# Isolated protocol fixture; do not point at a user desktop or accessibility bus.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/document_range_peer.c" -o "$lab/peer" $(pkg-config --cflags --libs gio-2.0)
cc -Wall -Wextra -Werror -O2 "$here/range_native_probe.c" -o "$lab/native-probe" $(pkg-config --cflags --libs gio-2.0)
cc -Wall -Wextra -Werror -O2 "$here/cancellation_native_probe.c" -o "$lab/cancellation-probe" $(pkg-config --cflags --libs gio-2.0)
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" \
    ALLALOUD_ISOLATED_ATSPI_TEST=1 dbus-run-session -- python3 "$here/range_probe.py" "$lab/peer" "$lab/native-probe" "$lab/cancellation-probe"

