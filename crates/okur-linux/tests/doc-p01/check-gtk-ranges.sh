#!/usr/bin/env bash
# Real GTK3 on authenticated private Xvnc display; no TCP listeners, no user desktop.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mode=${1:-gtk}
if test $# -gt 1; then
    test $# -eq 2
    export ALLALOUD_FIXTURE_SCALAR_BINARY=$(realpath "$2")
    test -x "$ALLALOUD_FIXTURE_SCALAR_BINARY"
fi
case "$mode" in
    gtk) package=gtk+-3.0 ;;
    gtk-large-mutation) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_MUTATE_LARGE=1 ;;
    gtk-large-recovery) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_MUTATE_LARGE=1 ALLALOUD_FIXTURE_STALL_RECOVERY=1 ;;
    gtk-large-wrapped-mutation) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_MUTATE_LARGE=1 ALLALOUD_FIXTURE_WRAP_CHAR=1 ;;
    gtk-large-paragraph-mutation) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_MUTATE_LARGE=1 ALLALOUD_FIXTURE_PARAGRAPHS=1 ;;
    gtk-action) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_ACTION=1 ALLALOUD_FIXTURE_PARAGRAPHS=1 ;;
    gtk-focus) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_FOCUS=1 ;;
    gtk-focus-xres) package=gtk+-3.0; mode=gtk; export ALLALOUD_FIXTURE_FOCUS=1 ALLALOUD_FIXTURE_XRES=1 ;;
    webkit) package=webkit2gtk-4.1 ;;
    *) echo "expected gtk, gtk-large-mutation, gtk-large-recovery, gtk-large-wrapped-mutation, gtk-large-paragraph-mutation, gtk-action, gtk-focus, gtk-focus-xres or webkit" >&2; exit 2 ;;
esac
if test "${ALLALOUD_FIXTURE_STALL_RECOVERY:-}" = 1; then test -n "${ALLALOUD_FIXTURE_SCALAR_BINARY:-}"; fi
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/${mode}_range_fixture.c" -o "$lab/provider" $(pkg-config --cflags --libs "$package")
if test "${ALLALOUD_FIXTURE_SCALAR_BINARY:-}" != ""; then
    test "${ALLALOUD_FIXTURE_FOCUS:-}" = 1 || test "${ALLALOUD_FIXTURE_STALL_RECOVERY:-}" = 1
    cc -Wall -Wextra -Werror -O2 "$here/a11y_bus_fixture.c" -o "$lab/shim" $(pkg-config --cflags --libs gio-2.0)
fi
if test "${ALLALOUD_FIXTURE_FOCUS:-}" = 1; then
    flags=()
    libs=(x11)
    if test "${ALLALOUD_FIXTURE_XRES:-}" = 1; then
        pkg-config --exists xres
        flags=(-DALLALOUD_HAVE_XRES)
        libs+=(xres)
    fi
    cc -Wall -Wextra -Werror -O2 "${flags[@]}" "$here/x11_focus_witness.c" -o "$lab/focus-witness" $(pkg-config --cflags --libs "${libs[@]}")
fi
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
if test "${ALLALOUD_FIXTURE_XRES:-}" = 1; then
    Xvfb "$DISPLAY" -auth "$XAUTHORITY" -nolisten tcp -screen 0 800x600x24 > "$lab/x.log" 2>&1 &
else
    Xvnc "$DISPLAY" -auth "$XAUTHORITY" -nolisten tcp -rfbport -1 \
        -rfbunixpath "$lab/vnc.sock" -rfbunixmode 0600 -geometry 800x600 -depth 24 > "$lab/x.log" 2>&1 &
fi
xp=$!
rp= gp= shim=
trap 'for p in "$gp" "$rp" "$shim" "$xp"; do if test -n "$p"; then kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; fi; done' EXIT
for i in {1..50}; do
    kill -0 "$xp"
    if xdpyinfo >/dev/null 2>&1; then break; fi
    sleep .05
done
xdpyinfo >/dev/null
export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" NO_AT_BRIDGE=0 LC_ALL=C.UTF-8
export ALLALOUD_FIXTURE_JOURNAL="$lab/revision" ALLALOUD_FIXTURE_IDLE_JOURNAL="$lab/idle"
export ALLALOUD_FIXTURE_ACTION_JOURNAL="$lab/action" ALLALOUD_FIXTURE_FOCUS_JOURNAL="$lab/focus"
export ALLALOUD_FIXTURE_FOCUS_WITNESS="$lab/focus-witness"
if test "${ALLALOUD_FIXTURE_SCALAR_BINARY:-}" != ""; then
    env -u DISPLAY -u WAYLAND_DISPLAY ALLALOUD_ISOLATED_ATSPI_TEST=1 "$lab/shim" > "$lab/shim-ready" &
    shim=$!
    for i in {1..100}; do
        kill -0 "$shim"
        if grep -qx ready "$lab/shim-ready"; then break; fi
        sleep .02
    done
    grep -qx ready "$lab/shim-ready"
fi
/usr/libexec/at-spi2-registryd > "$lab/registry.log" 2>&1 &
rp=$!
# Avoid racing application registration against registry startup.
for i in {1..100}; do
    kill -0 "$rp"
    if gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true; then break; fi
    sleep .02
done
gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true
"$lab/provider" > "$lab/provider.log" 2>&1 &
gp=$!
probe="$here/${mode}_range_probe.py"
if test "${ALLALOUD_FIXTURE_ACTION:-}" = 1; then probe="$here/gtk_action_probe.py"; fi
if test "${ALLALOUD_FIXTURE_FOCUS:-}" = 1; then probe="$here/gtk_focus_probe.py"; fi
if ! python3 "$probe" "$gp"; then cat "$lab/provider.log" >&2; exit 1; fi
LAB
