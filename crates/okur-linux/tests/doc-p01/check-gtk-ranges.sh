#!/usr/bin/env bash
# Real GTK3 on authenticated private Xvnc display; no TCP listeners, no user desktop.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mode=${1:-gtk}
case "$mode" in
    gtk) package=gtk+-3.0 ;;
    webkit) package=webkit2gtk-4.1 ;;
    *) echo "expected gtk or webkit" >&2; exit 2 ;;
esac
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/${mode}_range_fixture.c" -o "$lab/provider" $(pkg-config --cflags --libs "$package")
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" GIO_USE_VFS=local \
    dbus-run-session -- bash -s -- "$lab" "$here" "$mode" <<'LAB'
set -euo pipefail
lab=$1
here=$2
mode=$3
export XAUTHORITY="$lab/Xauthority"
touch "$XAUTHORITY"
chmod 600 "$XAUTHORITY"
n=
for candidate in $(seq 120 159); do
    if test ! -e "/tmp/.X11-unix/X$candidate" && test ! -e "/tmp/.X$candidate-lock"; then
        n=$candidate; break
    fi
done
test -n "$n"
export DISPLAY=:$n
xauth -f "$XAUTHORITY" add "$DISPLAY" . "$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
Xvnc "$DISPLAY" -auth "$XAUTHORITY" -nolisten tcp -rfbport -1 \
    -rfbunixpath "$lab/vnc.sock" -rfbunixmode 0600 -geometry 800x600 -depth 24 > "$lab/x.log" 2>&1 &
xp=$!
rp= gp=
trap 'for p in "$gp" "$rp" "$xp"; do if test -n "$p"; then kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; fi; done' EXIT
for i in {1..50}; do
    kill -0 "$xp"
    if xdpyinfo >/dev/null 2>&1; then break; fi
    sleep .05
done
xdpyinfo >/dev/null
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" NO_AT_BRIDGE=0 LC_ALL=C.UTF-8
/usr/libexec/at-spi2-registryd > "$lab/registry.log" 2>&1 &
rp=$!
"$lab/provider" > "$lab/provider.log" 2>&1 &
gp=$!
if ! python3 "$here/${mode}_range_probe.py"; then cat "$lab/provider.log" >&2; exit 1; fi
LAB

