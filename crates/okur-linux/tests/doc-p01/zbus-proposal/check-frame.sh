#!/usr/bin/env bash
# Isolated private session; existing peer is the independent oracle.
set -euo pipefail
test $# -eq 1
binary=$(realpath "$1")
test -x "$binary"
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/../document_range_peer.c" -o "$lab/peer" $(pkg-config --cflags --libs gio-2.0)
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" ALLALOUD_ISOLATED_ATSPI_TEST=1 \
    dbus-run-session -- python3 - "$lab/peer" "$binary" <<'PY'
import ast
import select
import subprocess
import sys
peer=subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, text=True)
try:
    assert select.select([peer.stdout],[],[],3)[0]
    assert peer.stdout.readline().strip()=="ready"
    owner,=ast.literal_eval(subprocess.check_output(["gdbus","call","--session",
        "--timeout","2","--dest","org.freedesktop.DBus","--object-path",
        "/org/freedesktop/DBus","--method","org.freedesktop.DBus.GetNameOwner",
        "org.allaloud.DocumentFixture"],text=True))
    subprocess.run([sys.argv[2],owner],check=True,timeout=15)
finally:
    if peer.poll() is None:
        peer.terminate()
        peer.wait(timeout=3)
    peer.stdout.close()
PY
