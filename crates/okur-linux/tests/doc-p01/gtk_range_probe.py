"""Real GTK provider, synthetic content; direct scalar/index/range probes only."""
import ast
import re
import subprocess
import time
import statistics
import os
import signal
import sys
from pathlib import Path

DBUS="org.freedesktop.DBus"
ACCESSIBLE="org.a11y.atspi.Accessible"
TEXT="org.a11y.atspi.Text"
REG="org.a11y.atspi.Registry"
ROOT="/org/a11y/atspi/accessible/root"
times=[]
def call(dest,path,method,*args):
    start=time.monotonic()
    result=subprocess.run(["gdbus","call","--session","--timeout","2","--dest",dest,
        "--object-path",path,"--method",method,*map(str,args)],
        capture_output=True,text=True,check=True)
    times.append((time.monotonic()-start)*1000)
    return result.stdout.strip()
def prop(dest,path,interface,name):
    return call(dest,path,DBUS+".Properties.Get",interface,name)
def count(dest,path,interface,name):
    return int(re.search(r"(\d+)>",prop(dest,path,interface,name)).group(1))
def ref(s):
    return ast.literal_eval(s.replace("objectpath ",""))[0]
def children(dest,path):
    n=count(dest,path,ACCESSIBLE,"ChildCount")
    if n>32: raise RuntimeError("unexpected fixture structure width")
    return [ref(call(dest,path,ACCESSIBLE+".GetChildAtIndex",i)) for i in range(n)]
# The session bus contains only this registry and the fixture application.
deadline=time.monotonic()+10
apps=[]
while time.monotonic()<deadline:
    try:
        apps=children(REG,ROOT)
        if apps: break
    except subprocess.CalledProcessError: pass
    time.sleep(.1)
assert len(apps)==1, apps
stack=apps[:]
seen=set()
ordinary=short=protected=None
while stack:
    dest,path=stack.pop()
    if (dest,path) in seen: raise AssertionError("fixture cycle")
    seen.add((dest,path))
    assert len(seen)<=32
    role,=ast.literal_eval(call(dest,path,ACCESSIBLE+".GetRoleName"))
    # Role checked before any text. No Name or Text reads on protected entry.
    if role=="password text":
        protected=(dest,path)
        continue
    if role=="text":
        length=count(dest,path,TEXT,"CharacterCount")
        if length==600000:
            ordinary=(dest,path)
        elif length==4:
            short=(dest,path)
        else:
            raise AssertionError("unexpected ordinary text extent")
        continue
    stack.extend(children(dest,path))
assert ordinary and short and protected, (bool(ordinary),bool(short),bool(protected))
dest,path=ordinary
assert count(dest,path,TEXT,"CharacterCount")==600000
pattern="\u05d0\U0001f642a\u0301"
paragraphs=bool(os.environ.get("ALLALOUD_FIXTURE_PARAGRAPHS"))
def expected_scalar(index):
    if paragraphs and index % 256 == 255:
        return "\n"
    return pattern[index % 4]
range_times=[]
for begin,end in ((0,1024),(299999,301023),(599000,600000),(600000,600000)):
    text,=ast.literal_eval(call(dest,path,TEXT+".GetText",begin,end))
    range_times.append(times[-1])
    assert text=="".join(expected_scalar(i) for i in range(begin,end))
    assert len(text.encode("utf-8"))<=4096
print(f"PASS: actual GTK3 provider indexed navigation ({len(seen)} fixture objects), protected role recognized before text, 600000 scalars; four sampled ranges, median {statistics.median(range_times):.1f} ms, max {max(range_times):.1f} ms including gdbus subprocess")


# Independent application mutation: the test controls only its own child PID.
# A same-length replacement keeps the original object and native counts.
large_mutation=bool(os.environ.get("ALLALOUD_FIXTURE_MUTATE_LARGE"))
dest,path=ordinary if large_mutation else short
expected_count=600000 if large_mutation else 4
before,=ast.literal_eval(call(dest,path,TEXT+".GetText",0,4))
assert before==pattern
os.kill(int(sys.argv[1]),signal.SIGUSR1)
journal=Path(os.environ["ALLALOUD_FIXTURE_JOURNAL"])
deadline=time.monotonic()+3
while not journal.exists() and time.monotonic()<deadline:
    time.sleep(.02)
assert journal.read_text().strip()=="2"
try:
    assert count(dest,path,TEXT,"CharacterCount")==expected_count
except subprocess.CalledProcessError as exc:
    idle=Path(os.environ["ALLALOUD_FIXTURE_IDLE_JOURNAL"]).exists()
    print("FAIL: fixture mutation committed, subsequent provider count query failed:", exc.stderr.strip(), "post-mutation main-loop idle observed:", idle, file=sys.stderr)
    raise
after,=ast.literal_eval(call(dest,path,TEXT+".GetText",0,4))
assert after=="\u05d0\U0001f642b\u0301" and after!=before
print(f"PASS: actual GTK same-object, same-length mutation ({expected_count} scalars); independent fixture revision journal and changed original range")
