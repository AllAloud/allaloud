#!/usr/bin/env bash
# Own the exact bus daemon that is terminated; never signal an existing bus.
set -euo pipefail
test $# -ge 1 && test $# -le 2
mode=${2:-bus}
case "$mode" in bus|registry|registry-alias) ;; *) exit 2 ;; esac
binary=$(realpath "$1")
test -x "$binary"
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
bus= shim= registry= probe=
trap 'for p in "$probe" "$registry" "$shim" "$bus"; do if test -n "$p"; then kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; fi; done; rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/a11y_bus_fixture.c" -o "$lab/shim" $(pkg-config --cflags --libs gio-2.0)
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS
export XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" ALLALOUD_ISOLATED_ATSPI_TEST=1
dbus-daemon --session --nofork --address="unix:path=$lab/bus.sock" --print-address=1 > "$lab/address" &
bus=$!
for i in {1..100}; do
    kill -0 "$bus"
    if test -s "$lab/address"; then break; fi
    sleep .02
done
test -s "$lab/address"
export DBUS_SESSION_BUS_ADDRESS=$(cat "$lab/address")
if test "$mode" = registry-alias; then
    export ALLALOUD_FIXTURE_REGISTRY_ALIAS=1
else
    unset ALLALOUD_FIXTURE_REGISTRY_ALIAS
fi
"$lab/shim" > "$lab/shim-ready" &
shim=$!
for i in {1..100}; do
    kill -0 "$shim"
    if grep -qx ready "$lab/shim-ready"; then break; fi
    sleep .02
done
grep -qx ready "$lab/shim-ready"
if test "$mode" != registry-alias; then
    /usr/libexec/at-spi2-registryd > "$lab/registry.log" 2>&1 &
    registry=$!
fi
for i in {1..100}; do
    if test -n "$registry"; then kill -0 "$registry"; fi
    if gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true; then break; fi
    sleep .02
done
gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true
export ALLALOUD_FIXTURE_BUS_READY="$lab/owner-ready"
"$binary" --ignored --exact passive::tests::native_passive_bus_loss_retires_owner --nocapture &
probe=$!
for i in {1..300}; do
    kill -0 "$probe"
    if test -s "$ALLALOUD_FIXTURE_BUS_READY"; then break; fi
    sleep .02
done
test -s "$ALLALOUD_FIXTURE_BUS_READY"
if test "$mode" = registry-alias; then
    original=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetNameOwner org.a11y.atspi.Registry | python3 -c 'import ast,sys;print(ast.literal_eval(sys.stdin.read())[0])')
    original_bus=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetId)
    kill -USR2 "$shim"
    wait "$probe"
    probe=
    test "$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetId)" = "$original_bus"
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner "$original" | grep -Fx '(true,)'
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -Fx '(false,)'
    echo "PASS: registry alias released while original unique owner survives; passive owner retired"
    exit 0
fi
if test "$mode" = registry; then
    original=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetNameOwner org.a11y.atspi.Registry | python3 -c 'import ast,sys;print(ast.literal_eval(sys.stdin.read())[0])')
    original_bus=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetId)
    kill "$registry"
    wait "$registry" || true
    registry=
    wait "$probe"
    probe=
    test "$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetId)" = "$original_bus"
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner "$original" | grep -Fx '(false,)'
    echo "PASS: original registry lost, passive owner retired, original daemon survives"
    exit 0
fi
kill "$bus"
wait "$bus" || true
bus=
wait "$probe"
probe=

