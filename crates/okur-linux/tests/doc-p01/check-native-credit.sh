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
if test "${ALLALOUD_CONTROL_REVIEW:-0}" = 1; then
    cases=(native_shared_connection_control_lifetime native_shared_connection_control_failure native_shared_connection_control_multiple native_shared_connection_control_default)
fi
if test "${ALLALOUD_SIGNAL_REVIEW:-0}" = 1; then
    cases=(native_shared_control_signal_pressure)
fi
if test "${ALLALOUD_PERSISTENT_REVIEW:-0}" = 1; then
    cases=(native_shared_persistent_page_handoff native_shared_persistent_busy_revocation)
fi
if test "${ALLALOUD_PERSISTENT_INFLIGHT_ONLY:-0}" = 1; then
    cases=(native_shared_persistent_inflight_revocation)
fi
if test "${ALLALOUD_W3_BINDING_REVIEW:-0}" = 1; then
    cases=(native_w3_shared_binding_persistent_pages native_w3_shared_binding_pressure_and_retention native_w3_shared_binding_setup_failure native_w3_shared_binding_busy_control_refusal)
fi
if test "${ALLALOUD_W3_RETIREMENT_REVIEW:-0}" = 1; then
    cases=(native_w3_shared_binding_busy_control_refusal native_w3_shared_retirement_full_partitions)
fi
if test "${ALLALOUD_PENDING_DRAIN_REVIEW:-0}" = 1; then
    cases=(native_w3_pending_map_correlation_and_drain)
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
env.pop("ALLALOUD_FIXTURE_SECOND_PEER",None)
if sys.argv[3]=="native_shared_typed_activate_receipt_only":
    env["ALLALOUD_FIXTURE_RECEIPT_ONLY"]="1"
peer=subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, text=True, env=env)
second=None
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
    if sys.argv[3]=="native_shared_connection_control_multiple":
        second_env=env.copy()
        second_env["ALLALOUD_FIXTURE_SECOND_PEER"]="1"
        second=subprocess.Popen([sys.argv[1]],stdout=subprocess.PIPE,text=True,env=second_env)
        assert select.select([second.stdout],[],[],3)[0]
        assert second.stdout.readline().strip()=="ready"
        env["ALLALOUD_FIXTURE_SECOND_OWNER"]=daemon("GetNameOwner","org.allaloud.DocumentFixture.Second")
        assert env["ALLALOUD_FIXTURE_SECOND_OWNER"]!=env["ALLALOUD_FIXTURE_OWNER"]
        # D-Bus daemon-issued process identity of the two independent fixtures.
        def pid_of(name):
            out=subprocess.check_output(["gdbus","call","--session","--timeout","2","--dest",
                "org.freedesktop.DBus","--object-path","/org/freedesktop/DBus","--method",
                "org.freedesktop.DBus.GetConnectionUnixProcessID",name],text=True)
            return int(out.strip().removeprefix("(uint32 ").removesuffix(",)"))
        assert pid_of(env["ALLALOUD_FIXTURE_OWNER"])==peer.pid
        assert pid_of(env["ALLALOUD_FIXTURE_SECOND_OWNER"])==second.pid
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
    if sys.argv[3] in ("native_shared_persistent_inflight_revocation","native_w3_pending_map_correlation_and_drain"):
        pending=subprocess.check_output(["gdbus","call","--session","--timeout","2",
            "--dest",env["ALLALOUD_FIXTURE_OWNER"],"--object-path","/org/allaloud/DocumentFixture",
            "--method","org.freedesktop.DBus.Properties.Get","org.allaloud.FixtureControl","Pending"],text=True)
        assert pending.strip()=="(<uint32 0>,)"
        assert daemon("NameHasOwner",env["ALLALOUD_FIXTURE_OWNER"]) is True
        print("Independent supervisor: original provider alive, pending native work drained.")
    if sys.argv[3]=="native_shared_provider_retirement":
        assert peer.wait(timeout=3)==0
        assert daemon("NameHasOwner",env["ALLALOUD_FIXTURE_OWNER"]) is False
        print("Independent supervisor: original provider exited and native owner is absent.")
finally:
    if second is not None:
        if second.poll() is None:
            second.terminate()
            second.wait(timeout=3)
        second.stdout.close()
    if peer.poll() is None:
        peer.terminate()
        peer.wait(timeout=3)
    peer.stdout.close()
PY
done
