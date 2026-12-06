"""Independent synthetic peer oracle; not production C1 or document credits."""
import ast
import hashlib
import re
import select
import subprocess
import sys
import time

BUS = "org.allaloud.DocumentFixture"
ROOT = "/org/allaloud/DocumentFixture"
CONTROL = "org.allaloud.FixtureControl"
DBUS = "org.freedesktop.DBus"
TEXT = "org.a11y.atspi.Text"
ACCESSIBLE = "org.a11y.atspi.Accessible"

def start_peer():
    peer = subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, text=True)
    if not select.select([peer.stdout], [], [], 3)[0] or peer.stdout.readline().strip() != "ready":
        peer.terminate()
        peer.wait(timeout=3)
        raise RuntimeError("fixture peer failed to register")
    return peer

def stop_peer(peer):
    if peer.poll() is None:
        peer.terminate()
        peer.wait(timeout=3)
    peer.stdout.close()

def argv(dest, path, method, *args):
    return ["gdbus", "call", "--session", "--timeout", "2", "--dest", dest,
            "--object-path", path, "--method", method, *map(str, args)]

def call(dest, method, *args, path=ROOT):
    return subprocess.run(argv(dest,path,method,*args), capture_output=True, text=True,
                          check=True).stdout.strip()

def owner():
    return ast.literal_eval(call(DBUS, DBUS+".GetNameOwner",BUS,path="/org/freedesktop/DBus"))[0]

def prop(dest, interface, name):
    result = call(dest,DBUS+".Properties.Get",interface,name)
    return int(re.search(r"(\d+)>",result).group(1))

def expect_error(dest, method, error, *args):
    try:
        call(dest,method,*args)
    except subprocess.CalledProcessError as exc:
        assert error in exc.stderr, exc.stderr
    else:
        raise AssertionError("expected explicit provider failure")

def read_text(dest, begin, end):
    value, = ast.literal_eval(call(dest,TEXT+".GetText",begin,end))
    return value

def expected(begin,end,revision):
    pattern = "\u05d0\U0001f642" + ("a" if revision % 2 else "b") + "\u0301"
    return "".join(pattern[i%4] for i in range(begin,end))

def wait_pending(dest):
    deadline = time.monotonic()+1
    while time.monotonic() < deadline:
        if prop(dest,CONTROL,"Pending") == 1:
            return
        time.sleep(.01)
    raise AssertionError("delayed request never entered peer")

peer=start_peer()
try:
    original=owner()
    assert original.startswith(":")
    assert prop(original,ACCESSIBLE,"ChildCount")==100001
    assert prop(original,TEXT,"CharacterCount")==600000
    started=time.monotonic()
    for index in (0,50000,100000):
        value=call(original,ACCESSIBLE+".GetChildAtIndex",index)
        assert f"child_{index}'" in value and original in value
    for begin,end in ((0,1024),(299999,301023),(599000,600000),(600000,600000)):
        value=read_text(original,begin,end)
        assert value==expected(begin,end,1)
        assert len(value.encode("utf-8"))<=4096
    expect_error(original,ACCESSIBLE+".GetChildAtIndex","InvalidArgs",100001)
    expect_error(original,TEXT+".GetText","InvalidArgs",0,600000)
    print(f"PASS: indexed children and bounded text samples; {(time.monotonic()-started)*1000:.1f} ms including client subprocesses")
    subprocess.run([sys.argv[3], original], check=True, timeout=10)
    subprocess.run([sys.argv[2], original], check=True, timeout=90)
    # Streaming full text coverage: independent reference hash, no giant string.
    received=hashlib.sha256()
    reference=hashlib.sha256()
    total=0
    for begin in range(0,600000,1024):
        end=min(begin+1024,600000)
        value=read_text(original,begin,end)
        encoded=value.encode("utf-8")
        assert len(value)==end-begin and len(encoded)<=4096
        total+=len(encoded)
        received.update(encoded)
        reference.update(expected(begin,end,1).encode("utf-8"))
    assert received.digest()==reference.digest() and total==1350000
    print("PASS: full 600000-scalar text streamed and independently hashed; 1350000 UTF-8 bytes")
    # Native protocol cancellation oracle: original unique owner and explicit
    # fixture revision, not a fabricated production AT-SPI revision.
    rev=prop(original,CONTROL,"Revision")
    call(original,CONTROL+".SetMode",1)
    delayed=subprocess.Popen(argv(original,ROOT,TEXT+".GetText",0,1024),
                             stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    wait_pending(original)
    call(original,CONTROL+".Advance")
    out,err=delayed.communicate(timeout=3)
    assert delayed.returncode==0,err
    assert ast.literal_eval(out)[0]==expected(0,1024,rev)
    assert owner()==original and prop(original,CONTROL,"Revision")!=rev
    call(original,CONTROL+".SetMode",0)
    assert read_text(original,0,1024)==expected(0,1024,rev+1)
    print("PASS: old reply returned after same-root revision change; original revision rejected by fixture oracle")
    call(original,CONTROL+".SetMode",2)
    oversized=read_text(original,0,1)
    assert len(oversized.encode("utf-8"))==8192 and len(oversized)>1
    print("PASS: bounded request received oversized 8192-byte text; oracle rejects after decoding (not a transport allocation bound)")
    call(original,CONTROL+".SetMode",3)
    expect_error(original,ACCESSIBLE+".GetChildAtIndex","UnknownObject",50000)
    print("PASS: missing in-range child explicit, not complete coverage")
    call(original,CONTROL+".SetMode",1)
    delayed=subprocess.Popen(argv(original,ROOT,TEXT+".GetText",0,1024),
                             stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    wait_pending(original)
    stop_peer(peer)
    out,err=delayed.communicate(timeout=3)
    assert delayed.returncode!=0 and not out
    assert ast.literal_eval(call(DBUS,DBUS+".NameHasOwner",original,path="/org/freedesktop/DBus").replace("false","False"))==(False,)
    # Old unique destination must remain unavailable even when alias/path reused.
    peer=start_peer()
    replacement=owner()
    assert replacement!=original
    expect_error(original,TEXT+".GetText","ServiceUnknown",0,1)
    assert read_text(replacement,0,4)==expected(0,4,1)
    print("PASS: peer disappeared during in-flight request, same alias/path restarted with different unique owner; no retarget")
finally:
    stop_peer(peer)

