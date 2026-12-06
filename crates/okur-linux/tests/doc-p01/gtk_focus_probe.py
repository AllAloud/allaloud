"""Independent native focus evidence; runner-owned private X11/GTK only."""
import ast
import ctypes
import os
from pathlib import Path
import re
import signal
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
    # A test-only observation epoch, not a C1 grant. Each observed boundary
    # advances even when the final native sample is identical to the first.
    epoch=1
    ticket=(epoch,original)
    os.kill(pid,signal.SIGUSR2)
    changed=wait_for(observation,lambda v:v==(windows[1],windows[1],False,True))
    assert changed!=original
    epoch+=1
    assert (epoch,changed)!=ticket
    assert scalar(call(owner,protected,ACC+".GetRole"))==PASSWORD
    os.kill(pid,signal.SIGUSR2)
    returned=wait_for(observation,lambda v:v==original)
    assert returned==original
    epoch+=1
    assert (epoch,returned)!=ticket
    # This checks observed transitions only; polling cannot detect an
    # unobserved A-B-A transition. Native event witnesses are still needed.
    assert bus("GetConnectionUnixProcessID",owner)==pid
    os.kill(pid,signal.SIGTERM)
    wait_for(lambda:call(DBUS,BUS_PATH,DBUS+".NameHasOwner",owner),
        lambda reply:reply=="(false,)")
    assert bus("GetId")==original_bus
    print("PASS: independent XGetInputFocus + AT-SPI focused state ordinary/protected/ordinary; original sampled epoch stale across observed A-B-A; provider exited while original bus survived; no protected content queried")
finally:
    x.XCloseDisplay(display)
