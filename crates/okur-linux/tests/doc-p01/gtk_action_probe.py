"""Native GTK capability test on the runner-owned private display and bus.

No production command admission, keyboard interception, or external app.
"""
import ast
import os
from pathlib import Path
import re
import subprocess
import sys
import time

DBUS = "org.freedesktop.DBus"
ACC = "org.a11y.atspi.Accessible"
ACTION = "org.a11y.atspi.Action"
ROOT = "/org/a11y/atspi/accessible/root"
REGISTRY = "org.a11y.atspi.Registry"
BUS_PATH = "/org/freedesktop/DBus"
BUTTON, PASSWORD = 43, 40
DEFUNCT, ENABLED, SENSITIVE, VISIBLE = 6, 8, 24, 30

def call(dest, path, method, *args):
    return subprocess.check_output(["gdbus", "call", "--session", "--timeout", "2",
        "--dest", dest, "--object-path", path, "--method", method, *map(str,args)],
        text=True, stderr=subprocess.PIPE).strip()

def tuple_value(s):
    return ast.literal_eval(re.sub(r"\b(?:uint32|int32|objectpath)\s+", "", s))

def scalar(s):
    return tuple_value(s)[0]

def children(dest, path):
    reply=call(dest,path,DBUS+".Properties.Get",ACC,"ChildCount")
    match=re.fullmatch(r"\(<(?:int32 )?(\d+)>,\)",reply)
    assert match,reply
    n=int(match.group(1))
    assert n<=32
    return [scalar(call(dest,path,ACC+".GetChildAtIndex",i)) for i in range(n)]

def bus(method,*args):
    return scalar(call(DBUS,BUS_PATH,DBUS+"."+method,*args))

def role(dest,path):
    return scalar(call(dest,path,ACC+".GetRole"))

def state(dest,path):
    words=scalar(call(dest,path,ACC+".GetState"))
    assert isinstance(words,list) and len(words)==2 and all(0<=x<=0xffffffff for x in words)
    return words[0] | (words[1]<<32)

def has(bits,flag):
    return bool(bits & (1<<flag))

def ordinary_button(dest,path):
    if role(dest,path)!=BUTTON:
        return False
    bits=state(dest,path)
    return not has(bits,DEFUNCT) and all(has(bits,f) for f in (ENABLED,SENSITIVE,VISIBLE))

assert os.environ.get("ALLALOUD_FIXTURE_ACTION")=="1"
assert os.environ.get("AT_SPI_BUS_ADDRESS")==os.environ.get("DBUS_SESSION_BUS_ADDRESS")
assert int(sys.argv[1])>0
original_bus=bus("GetId")
deadline=time.monotonic()+10
apps=[]
while time.monotonic()<deadline:
    try:
        apps=children(REGISTRY,ROOT)
        if apps: break
    except subprocess.CalledProcessError:
        pass
    time.sleep(.1)
assert len(apps)==1
owner,root=apps[0]
assert owner.startswith(":")
assert bus("GetConnectionUnixProcessID",owner)==int(sys.argv[1])
assert bus("GetConnectionUnixUser",owner)==os.getuid()
stack=[(owner,root)]
seen=set()
button=None
protected=False
while stack:
    dest,path=stack.pop()
    assert dest==owner and (dest,path) not in seen and len(seen)<32
    seen.add((dest,path))
    kind=role(dest,path)
    if kind==PASSWORD:
        protected=True
        continue
    if kind==BUTTON:
        assert button is None
        button=(dest,path)
        continue
    stack.extend(children(dest,path))
assert protected and button
dest,path=button
assert ordinary_button(dest,path)
assert scalar(call(dest,path,ACTION+".GetName",0))=="click"
journal=Path(os.environ["ALLALOUD_FIXTURE_ACTION_JOURNAL"])
assert not journal.exists()
# Independently verify the exact original identity and current state again.
assert bus("GetId")==original_bus
assert bus("GetConnectionUnixProcessID",owner)==int(sys.argv[1])
assert ordinary_button(dest,path)
assert call(dest,path,ACTION+".DoAction",0)=="(true,)"
deadline=time.monotonic()+2
while not journal.exists() and time.monotonic()<deadline:
    time.sleep(.01)
assert journal.read_text()=="1\n"
# Application disables the button in the callback. Same native object is
# no longer an eligible target; don't dispatch a second action.
assert role(dest,path)==BUTTON and not ordinary_button(dest,path)
assert journal.read_text()=="1\n"
print("PASS: actual GTK numeric role/state, unique sender + bus/PID/UID, independent one-shot click journal, same-object state revocation; no protected content acquired")
