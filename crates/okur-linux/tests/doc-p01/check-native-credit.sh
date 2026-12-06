#!/usr/bin/env bash
# Each native test receives a fresh private bus and independent fixture peer.
set -euo pipefail
test $# -eq 1
binary=$(realpath "$1")
test -x "$binary"
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
lab=$(mktemp -d)
trap 'rm -rf -- "$lab"' EXIT
cc -Wall -Wextra -Werror -O2 "$here/document_range_peer.c" -o "$lab/peer" $(pkg-config --cflags --libs gio-2.0)
cases=(native_shared_full_unicode_and_retry native_shared_revision_change native_shared_retained_cancel_pressure native_shared_parent_close_race native_shared_provider_retirement native_shared_cancel_inflight native_shared_typed_focus native_shared_typed_activate_observed native_shared_typed_activate_receipt_only)
if test "${ALLALOUD_ATOMIC_SCRATCH_ONLY:-0}" = 1; then
    cases=(native_shared_retained_cancel_pressure native_shared_parent_close_race native_shared_cancel_inflight)
fi
if test "${ALLALOUD_HEADER_REVIEW:-0}" = 1; then
    cases=(native_shared_retained_cancel_pressure native_shared_header_refusal_recovery native_shared_cancel_inflight)
fi
if test "${ALLALOUD_HEAP_OBSERVATION_ONLY:-0}" = 1; then
    cases=(native_shared_heap_observation)
fi
for case in "${cases[@]}"; do
    mkdir -m 700 "$lab/$case" "$lab/$case/cache"
    env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS -u AT_SPI_BUS_ADDRESS \
        XDG_RUNTIME_DIR="$lab/$case" XDG_CACHE_HOME="$lab/$case/cache" ALLALOUD_ISOLATED_ATSPI_TEST=1 \
        dbus-run-session -- python3 - "$lab/peer" "$binary" "$case" <<'PY'
import ast,os,select,subprocess,sys
from pathlib import Path
env=os.environ.copy()
journal=Path(env["XDG_RUNTIME_DIR"])/"action-journal"
env["ALLALOUD_FIXTURE_ACTION_JOURNAL"]=str(journal)
env.pop("ALLALOUD_FIXTURE_RECEIPT_ONLY",None)
if sys.argv[3]=="native_shared_typed_activate_receipt_only":
    env["ALLALOUD_FIXTURE_RECEIPT_ONLY"]="1"
peer=subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, text=True, env=env)
def daemon(method,*args):
    out=subprocess.check_output(["gdbus","call","--session","--timeout","2",
        "--dest","org.freedesktop.DBus","--object-path","/org/freedesktop/DBus",
        "--method","org.freedesktop.DBus."+method,*args],text=True)
    if out.strip()=="(false,)": return False
    if out.strip()=="(true,)": return True
    return ast.literal_eval(out)[0]
try:
    assert select.select([peer.stdout],[],[],3)[0]
    assert peer.stdout.readline().strip()=="ready"
    env["ALLALOUD_FIXTURE_OWNER"]=daemon("GetNameOwner","org.allaloud.DocumentFixture")
    env["ALLALOUD_FIXTURE_BUS_ID"]=daemon("GetId")
    name="events::document_publication::tests::linux_fixture_review::native::"+sys.argv[3]
    if sys.argv[3].startswith("native_shared_typed_"):
        name="command_admission::tests::linux_native_command_review::"+sys.argv[3]
    result=subprocess.run([sys.argv[2],"--ignored","--exact",name,"--nocapture"],
        env=env,capture_output=True,text=True,timeout=90)
    print(result.stdout,end="")
    print(result.stderr,end="",file=sys.stderr)
    assert result.returncode==0 and "1 passed; 0 failed" in result.stdout, result.returncode
    if sys.argv[3].startswith("native_shared_typed_activate_"):
        calls=subprocess.check_output(["gdbus","call","--session","--timeout","2",
            "--dest",env["ALLALOUD_FIXTURE_OWNER"],"--object-path","/org/allaloud/DocumentFixture",
            "--method","org.freedesktop.DBus.Properties.Get","org.allaloud.FixtureControl","ActionCalls"],text=True)
        assert calls.strip()=="(<uint32 1>,)"
        if sys.argv[3].endswith("_observed"):
            assert journal.read_text()=="1\n"
        else:
            assert not journal.exists()
        print("Independent supervisor: one native action call, expected application effect journal status.")
    if sys.argv[3]=="native_shared_provider_retirement":
        assert peer.wait(timeout=3)==0
        assert daemon("NameHasOwner",env["ALLALOUD_FIXTURE_OWNER"]) is False
        print("Independent supervisor: original provider exited and native owner is absent.")
finally:
    if peer.poll() is None:
        peer.terminate()
        peer.wait(timeout=3)
    peer.stdout.close()
PY
done
