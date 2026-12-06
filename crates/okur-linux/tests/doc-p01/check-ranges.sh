#!/usr/bin/env bash
# Isolated protocol fixture; do not point at a user desktop or accessibility bus.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
mkdir -m 700 "$lab/runtime" "$lab/cache"
cc -Wall -Wextra -Werror -O2 "$here/document_range_peer.c" -o "$lab/peer" $(pkg-config --cflags --libs gio-2.0)
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$lab/runtime" XDG_CACHE_HOME="$lab/cache" \
    ALLALOUD_ISOLATED_ATSPI_TEST=1 dbus-run-session -- bash -s -- "$lab" <<'LAB'
set -euo pipefail
lab=$1
"$lab/peer" > "$lab/ready" &
peer=$!
trap 'kill "$peer" 2>/dev/null || true; wait "$peer" 2>/dev/null || true' EXIT
for i in {1..100}; do
    if grep -qx ready "$lab/ready"; then break; fi
    sleep .02
done
grep -qx ready "$lab/ready"
python3 - <<'PY'
import ast, subprocess, time
BUS = 'org.allaloud.DocumentFixture'
ROOT = '/org/allaloud/DocumentFixture'
def call(method, *args):
    result = subprocess.run(['gdbus','call','--session','--timeout','2',
        '--dest',BUS,'--object-path',ROOT,'--method',method,*map(str,args)],
        capture_output=True, text=True, check=True)
    return result.stdout.strip()
assert '100001' in call('org.freedesktop.DBus.Properties.Get','org.a11y.atspi.Accessible','ChildCount')
assert '600000' in call('org.freedesktop.DBus.Properties.Get','org.a11y.atspi.Text','CharacterCount')
start = time.monotonic()
for index in (0, 50000, 100000):
    value = call('org.a11y.atspi.Accessible.GetChildAtIndex',index)
    assert f"child_{index}'" in value
pattern = '\u05d0\U0001f642a\u0301'
for begin,end in ((0,1024),(299999,301023),(599000,600000),(600000,600000)):
    value, = ast.literal_eval(call('org.a11y.atspi.Text.GetText',begin,end))
    assert value == ''.join(pattern[i%4] for i in range(begin,end))
    assert len(value.encode('utf-8')) <= 4096
for method,args in (('org.a11y.atspi.Accessible.GetChildAtIndex',(100001,)),
                    ('org.a11y.atspi.Text.GetText',(0,600000))):
    try:
        call(method,*args)
    except subprocess.CalledProcessError as e:
        assert 'InvalidArgs' in e.stderr
    else:
        raise AssertionError('expected explicit range rejection')
print(f'PASS: 100001 logical children, 600000 scalars / 1350000 logical UTF-8 bytes; indexed child and bounded text samples; {(time.monotonic()-start)*1000:.1f} ms (includes subprocess overhead)')
PY
LAB

