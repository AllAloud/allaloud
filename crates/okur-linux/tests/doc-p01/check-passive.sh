#!/usr/bin/env bash
# Run exact native tests on a disposable bus, without a separate bus launcher.
set -euo pipefail
test $# -ge 1 && test $# -le 2
mode=${2:-all}
case "$mode" in all|launcher|scalar) ;; *) exit 2;; esac
binary=$(realpath "$1")
test -x "$binary"
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/a11y_bus_fixture.c" -o "$lab/shim" $(pkg-config --cflags --libs gio-2.0)
cc -Wall -Wextra -Werror -O2 "$here/document_range_peer.c" -o "$lab/peer" $(pkg-config --cflags --libs gio-2.0)
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" ALLALOUD_ISOLATED_ATSPI_TEST=1 \
    dbus-run-session -- bash -s -- "$lab" "$binary" "$mode" <<'LAB'
set -euo pipefail
lab=$1
binary=$2
mode=$3
if test "$mode" = launcher; then
    export ALLALOUD_FIXTURE_LAUNCHER_LOSS=1 ALLALOUD_FIXTURE_LAUNCHER_ARM="$lab/launcher-arm"
fi
"$lab/shim" > "$lab/ready" &
shim=$!
registry=
peer=
trap 'for p in "$peer" "$registry" "$shim"; do if test -n "$p"; then kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; fi; done' EXIT
for i in {1..100}; do
    if grep -qx ready "$lab/ready"; then break; fi
    sleep .02
done
grep -qx ready "$lab/ready"
/usr/libexec/at-spi2-registryd > "$lab/registry.log" 2>&1 &
registry=$!
for i in {1..100}; do
    if gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
        --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true; then break; fi
    sleep .02
done
gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus \
    --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -q true
if test "$mode" = launcher; then
    original=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetNameOwner org.a11y.Bus | python3 -c 'import ast,sys;print(ast.literal_eval(sys.stdin.read())[0])')
    touch "$ALLALOUD_FIXTURE_LAUNCHER_ARM"
    "$binary" --ignored --exact passive::tests::native_passive_launcher_changed --nocapture
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner org.a11y.Bus | grep -Fx '(false,)'
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner "$original" | grep -Fx '(true,)'
    gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner org.a11y.atspi.Registry | grep -Fx '(true,)'
    exit 0
fi
if test "$mode" = all; then
    "$binary" --ignored --exact passive::tests::native_passive_subscription_lifecycle
    "$binary" --ignored --exact passive::tests::native_focus_signal_prefilter
fi
"$lab/peer" > "$lab/peer-ready" &
peer=$!
for i in {1..100}; do
    if grep -qx ready "$lab/peer-ready"; then break; fi
    sleep .02
done
grep -qx ready "$lab/peer-ready"
export ALLALOUD_FIXTURE_OWNER=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetNameOwner org.allaloud.DocumentFixture | python3 -c 'import ast,sys;print(ast.literal_eval(sys.stdin.read())[0])')
export ALLALOUD_FIXTURE_BUS_ID=$(gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetId | python3 -c 'import ast,sys;print(ast.literal_eval(sys.stdin.read())[0])')
export ALLALOUD_FIXTURE_PID="$peer" ALLALOUD_FIXTURE_UID=$(id -u)
"$binary" --ignored --exact passive::tests::native_same_owner_scalar_observation --nocapture
"$binary" --ignored --exact passive::tests::native_same_owner_scalar_negative_cases --nocapture
if test "$mode" = scalar; then exit 0; fi
"$binary" --ignored --exact passive::tests::native_raw_lifetime_boundaries --nocapture
wait "$peer"
peer=
gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.NameHasOwner "$ALLALOUD_FIXTURE_OWNER" | grep -Fx '(false,)'
LAB

