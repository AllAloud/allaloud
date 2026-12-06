"""Independent native focus evidence; runner-owned private X11/GTK only."""
import ast
import ctypes
import os
from pathlib import Path
import re
import signal
import selectors
import subprocess
import sys
import time

DBUS = "org.freedesktop.DBus"
ACC = "org.a11y.atspi.Accessible"
BUS_PATH = "/org/freedesktop/DBus"
REG = "org.a11y.atspi.Registry"
ROOT = "/org/a11y/atspi/accessible/root"
FOCUSED = 12
PASSWORD = 40
assert os.environ.get("ALLALOUD_FIXTURE_FOCUS") == "1"
assert os.environ["AT_SPI_BUS_ADDRESS"] == os.environ["DBUS_SESSION_BUS_ADDRESS"]
pid = int(sys.argv[1])

def call(dest, path, method, *args):
    return subprocess.check_output(["gdbus", "call", "--session", "--timeout", "2",
        "--dest", dest, "--object-path", path, "--method", method, *map(str,args)],
        text=True, stderr=subprocess.PIPE, timeout=4).strip()

def scalar(reply):
    return ast.literal_eval(re.sub(r"\b(?:uint32|int32|objectpath)\s+", "", reply))[0]

def bus(method, *args):
    return scalar(call(DBUS,BUS_PATH,DBUS+"."+method,*args))

def children(dest,path):
    reply = call(dest,path,DBUS+".Properties.Get",ACC,"ChildCount")
    match = re.fullmatch(r"\(<(?:int32 )?(\d+)>,\)",reply)
    assert match,reply
    n = int(match.group(1))
    assert n <= 16
    return [scalar(call(dest,path,ACC+".GetChildAtIndex",i)) for i in range(n)]

def state(dest,path):
    words = scalar(call(dest,path,ACC+".GetState"))
    assert len(words)==2
    return words[0] | (words[1]<<32)

x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.argtypes = [ctypes.c_char_p]
x.XOpenDisplay.restype = ctypes.c_void_p
x.XGetInputFocus.argtypes = [ctypes.c_void_p,ctypes.POINTER(ctypes.c_ulong),ctypes.POINTER(ctypes.c_int)]
x.XGetInputFocus.restype = ctypes.c_int
x.XCloseDisplay.argtypes = [ctypes.c_void_p]
display = x.XOpenDisplay(None)
assert display

def focus():
    window = ctypes.c_ulong()
    revert = ctypes.c_int()
    assert x.XGetInputFocus(display,ctypes.byref(window),ctypes.byref(revert))
    return window.value

def wait_for(get, predicate, seconds=5):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        try:
            value=get()
            if predicate(value): return value
        except (subprocess.CalledProcessError, FileNotFoundError):
            pass
        time.sleep(.025)
    raise AssertionError("fixture observation deadline expired")

witness=None
scalar_probe=None
selector=None
buffer=b""
def next_event(seconds=3):
    global buffer
    deadline=time.monotonic()+seconds
    while b"\n" not in buffer:
        remaining=deadline-time.monotonic()
        assert remaining>0 and selector.select(remaining),"native focus event deadline"
        chunk=os.read(witness.stdout.fileno(),1024)
        assert chunk,"native focus witness exited"
        buffer+=chunk
        assert len(buffer)<=4096
    line,buffer=buffer.split(b"\n",1)
    return line.decode("ascii")

def transition(from_window,to_window):
    # Event stream, not XGetInputFocus polling: both directions must be
    # observed before the next action. No intermediate state sampling.
    expected={f"out {from_window}",f"in {to_window}"}
    seen=set()
    for _ in range(16):
        event=next_event()
        if event in expected: seen.add(event)
        if seen==expected: return
    raise AssertionError(f"missing native focus transition {expected-seen}")

try:
    journal=Path(os.environ["ALLALOUD_FIXTURE_FOCUS_JOURNAL"])
    windows=wait_for(lambda: tuple(map(int,journal.read_text().split())),lambda ids: len(ids)==2)
    assert windows[0]!=windows[1] and all(w>1 for w in windows)
    original_bus=bus("GetId")
    apps=wait_for(lambda:children(REG,ROOT),lambda a:len(a)==1)
    owner,root=apps[0]
    assert owner.startswith(":")
    assert bus("GetConnectionUnixProcessID",owner)==pid
    assert bus("GetConnectionUnixUser",owner)==os.getuid()
    stack=[(owner,root)]
    seen=set()
    ordinary=protected=None
    while stack:
        dest,path=stack.pop()
        assert dest==owner and (dest,path) not in seen and len(seen)<16
        seen.add((dest,path))
        role=scalar(call(dest,path,ACC+".GetRole"))
        if role==PASSWORD:
            protected=path
            continue
        if role in (61,79): # AT-SPI text/entry; no Name or Text reads
            ordinary=path
            continue
        stack.extend(children(dest,path))
    assert ordinary and protected and ordinary!=protected
    def observation():
        before=focus()
        assert bus("GetId")==original_bus
        assert bus("GetConnectionUnixProcessID",owner)==pid
        a=bool(state(owner,ordinary)&(1<<FOCUSED))
        b=bool(state(owner,protected)&(1<<FOCUSED))
        after=focus()
        return before,after,a,b
    original=wait_for(observation,lambda v:v==(windows[0],windows[0],True,False))
    witness=subprocess.Popen([os.environ["ALLALOUD_FIXTURE_FOCUS_WITNESS"],
        str(windows[0]),str(windows[1]),str(pid)],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
    selector=selectors.DefaultSelector()
    selector.register(witness.stdout,selectors.EVENT_READ)
    identity=next_event()
    if os.environ.get("ALLALOUD_FIXTURE_XRES")=="1":
        assert identity==f"identity {pid}",identity
    else:
        assert identity=="identity unavailable",identity
    assert next_event()=="ready"
    # Same OS process birth witness, independently read for the fixture PID.
    def birth():
        fields=Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()
        return int(fields[19])
    born=birth()
    epoch=1
    ticket=(epoch,original)
    os.kill(pid,signal.SIGUSR2)
    transition(windows[0],windows[1])
    epoch+=1
    assert (epoch,original)!=ticket
    # Do not poll the intermediate X11 state. Actual server-generated
    # FocusOut/FocusIn is the independent evidence of the transition.
    os.kill(pid,signal.SIGUSR2)
    transition(windows[1],windows[0])
    epoch+=1
    returned=wait_for(observation,lambda v:v==original)
    assert returned==original and (epoch,returned)!=ticket
    assert birth()==born
    assert bus("GetConnectionUnixProcessID",owner)==pid
    # Separate protected-state observation after the event-only A-B-A case.
    os.kill(pid,signal.SIGUSR2)
    transition(windows[0],windows[1])
    changed=wait_for(observation,lambda v:v==(windows[1],windows[1],False,True))
    assert changed!=original
    assert scalar(call(owner,protected,ACC+".GetRole"))==PASSWORD
    os.kill(pid,signal.SIGUSR2)
    transition(windows[1],windows[0])
    assert wait_for(observation,lambda v:v==original)==original
    # Optional combined real-provider Rust scalar owner, independently
    # supervised by the original X11 and GIO observation witnesses.
    binary=os.environ.get("ALLALOUD_FIXTURE_SCALAR_BINARY")
    if binary:
        env=os.environ.copy()
        env.pop("DISPLAY",None)
        env.pop("WAYLAND_DISPLAY",None)
        env.update(ALLALOUD_ISOLATED_ATSPI_TEST="1",ALLALOUD_FIXTURE_OWNER=owner,
            ALLALOUD_FIXTURE_BUS_ID=original_bus,ALLALOUD_FIXTURE_PID=str(pid),
            ALLALOUD_FIXTURE_UID=str(os.getuid()),ALLALOUD_FIXTURE_ORDINARY_PATH=ordinary,
            ALLALOUD_FIXTURE_PROTECTED_PATH=protected)
        lab=Path(env["XDG_RUNTIME_DIR"])
        scalar_probe=subprocess.Popen([binary,"--ignored","--exact",
            "passive::tests::native_gtk_same_owner_foreground","--nocapture"],env=env,
            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
        def stage(name):
            deadline=time.monotonic()+4
            while not (lab/name).exists():
                assert scalar_probe.poll() is None,scalar_probe.stdout.read()
                assert time.monotonic()<deadline,name
                time.sleep(.01)
        stage("scalar-ordinary")
        assert focus()==windows[0] and birth()==born
        os.kill(pid,signal.SIGUSR2)
        transition(windows[0],windows[1])
        stage("scalar-stale")
        assert wait_for(observation,lambda v:v==(windows[1],windows[1],False,True))
        (lab/"scalar-protected-go").write_text("ready")
        stage("scalar-protected")
        output=scalar_probe.communicate(timeout=4)[0]
        print(output,end="")
        assert scalar_probe.returncode==0 and "1 passed; 0 failed" in output
        assert focus()==windows[1] and birth()==born
        scalar_probe=None
        os.kill(pid,signal.SIGUSR2)
        transition(windows[1],windows[0])
        assert wait_for(observation,lambda v:v==original)==original
        print("PASS: linked Rust scalar + independent X11/GIO witness")
    # Still a controlled fixture, not general composition/authority proof.
    assert bus("GetConnectionUnixProcessID",owner)==pid
    os.kill(pid,signal.SIGTERM)
    wait_for(lambda:call(DBUS,BUS_PATH,DBUS+".NameHasOwner",owner),
        lambda reply:reply=="(false,)")
    assert bus("GetId")==original_bus
    destroyed=set()
    for _ in range(16):
        event=next_event()
        if event.startswith("destroy "): destroyed.add(int(event.split()[1]))
        if destroyed==set(windows): break
    assert destroyed==set(windows)
    print("PASS: independent XGetInputFocus + AT-SPI focused state ordinary/protected/ordinary; event-only A-B-A revoked original sampled epoch; both native windows destroyed; provider exited while original bus survived; no protected content queried")
finally:
    if scalar_probe is not None:
        if scalar_probe.poll() is None:
            scalar_probe.terminate()
        try: output=scalar_probe.communicate(timeout=3)[0]
        except subprocess.TimeoutExpired:
            scalar_probe.kill()
            output=scalar_probe.communicate(timeout=3)[0]
        print(output,end="",file=sys.stderr)
    if selector is not None: selector.close()
    if witness is not None:
        witness.stdin.close()
        try:
            assert witness.wait(timeout=3)==0
        except subprocess.TimeoutExpired:
            witness.kill()
            witness.wait(timeout=3)
            raise
        finally:
            witness.stdout.close()
    x.XCloseDisplay(display)
