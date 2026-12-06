"""Real GTK provider, synthetic content; direct scalar/index/range probes only."""
import ast
import re
import subprocess
import time
import statistics
import os
import signal
import shutil
import sys
from pathlib import Path

DBUS="org.freedesktop.DBus"
ACCESSIBLE="org.a11y.atspi.Accessible"
TEXT="org.a11y.atspi.Text"
REG="org.a11y.atspi.Registry"
ROOT="/org/a11y/atspi/accessible/root"
times=[]
extent=int(os.environ.get("ALLALOUD_FIXTURE_SCALARS","600000"))
assert 4096<=extent<=600000 and extent%4==0
def cpu_ticks(pid):
    # Only our own disposable application, no user-process inspection.
    fields=Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()
    return int(fields[11])+int(fields[12])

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
        if length==extent:
            ordinary=(dest,path)
        elif length==4:
            short=(dest,path)
        else:
            raise AssertionError("unexpected ordinary text extent")
        continue
    stack.extend(children(dest,path))
assert ordinary and short and protected, (bool(ordinary),bool(short),bool(protected))
dest,path=ordinary
assert count(dest,path,TEXT,"CharacterCount")==extent
pattern="\u05d0\U0001f642a\u0301"
paragraphs=bool(os.environ.get("ALLALOUD_FIXTURE_PARAGRAPHS"))
def expected_scalar(index):
    if paragraphs and index % 256 == 255:
        return "\n"
    return pattern[index % 4]
range_times=[]
for begin,end in ((0,1024),(extent//2-1,extent//2+1023),(extent-1000,extent),(extent,extent)):
    text,=ast.literal_eval(call(dest,path,TEXT+".GetText",begin,end))
    range_times.append(times[-1])
    assert text=="".join(expected_scalar(i) for i in range(begin,end))
    assert len(text.encode("utf-8"))<=4096
print(f"PASS: actual GTK3 provider indexed navigation ({len(seen)} fixture objects), protected role recognized before text, {extent} scalars; four sampled ranges, median {statistics.median(range_times):.1f} ms, max {max(range_times):.1f} ms including gdbus subprocess")


# Independent application mutation: the test controls only its own child PID.
# A same-length replacement keeps the original object and native counts.
large_mutation=bool(os.environ.get("ALLALOUD_FIXTURE_MUTATE_LARGE"))
dest,path=ordinary if large_mutation else short
expected_count=extent if large_mutation else 4
before,=ast.literal_eval(call(dest,path,TEXT+".GetText",0,4))
assert before==pattern
pid=int(sys.argv[1])
diagnose=os.environ.get("ALLALOUD_FIXTURE_STACK_DIAGNOSTIC")=="1"
if diagnose:
    # Verify the exact runner-owned application before the optional
    # symbol-only stack sample. Never attach to an existing desktop app.
    assert os.environ["AT_SPI_BUS_ADDRESS"]==os.environ["DBUS_SESSION_BUS_ADDRESS"]
    bus_pid=call(DBUS,"/org/freedesktop/DBus",DBUS+".GetConnectionUnixProcessID",dest)
    assert int(re.fullmatch(r"\(uint32 (\d+),\)",bus_pid).group(1))==pid
    assert Path(f"/proc/{pid}").stat().st_uid==os.getuid()
    born=Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()[19]
recovery=os.environ.get("ALLALOUD_FIXTURE_STALL_RECOVERY")=="1"
worker=None
lab=Path(os.environ["XDG_RUNTIME_DIR"])
if recovery:
    assert large_mutation and extent==600000
    assert os.environ["AT_SPI_BUS_ADDRESS"]==os.environ["DBUS_SESSION_BUS_ADDRESS"]
    bus_id=ast.literal_eval(call(DBUS,"/org/freedesktop/DBus",DBUS+".GetId"))[0]
    bus_pid=call(DBUS,"/org/freedesktop/DBus",DBUS+".GetConnectionUnixProcessID",dest)
    assert int(re.fullmatch(r"\(uint32 (\d+),\)",bus_pid).group(1))==pid
    env=os.environ.copy()
    env.pop("DISPLAY",None)
    env.pop("WAYLAND_DISPLAY",None)
    env.update(ALLALOUD_ISOLATED_ATSPI_TEST="1",ALLALOUD_FIXTURE_OWNER=dest,
        ALLALOUD_FIXTURE_BUS_ID=bus_id,ALLALOUD_FIXTURE_PID=str(pid),
        ALLALOUD_FIXTURE_ORDINARY_PATH=path)
    worker=subprocess.Popen([env["ALLALOUD_FIXTURE_SCALAR_BINARY"],"--ignored","--exact",
        "passive::tests::native_gtk_stall_recovery","--nocapture"],env=env,
        stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    import atexit
    def cleanup_worker():
        if worker.poll() is None:
            worker.terminate()
            try: worker.wait(timeout=3)
            except subprocess.TimeoutExpired:
                worker.kill()
                worker.wait(timeout=3)
    atexit.register(cleanup_worker)
    deadline=time.monotonic()+4
    while not (lab/"stall-ready").exists():
        assert worker.poll() is None,worker.stdout.read()
        assert time.monotonic()<deadline
        time.sleep(.01)
os.kill(pid,signal.SIGUSR1)
journal=Path(os.environ["ALLALOUD_FIXTURE_JOURNAL"])
deadline=time.monotonic()+3
while not journal.exists() and time.monotonic()<deadline:
    time.sleep(.02)
assert journal.read_text().strip()=="2"
if recovery:
    (lab/"stall-go").write_text("ready")
start=time.monotonic()
ticks=cpu_ticks(pid)
try:
    assert count(dest,path,TEXT,"CharacterCount")==expected_count
except subprocess.CalledProcessError as exc:
    idle=Path(os.environ["ALLALOUD_FIXTURE_IDLE_JOURNAL"]).exists()
    print("FAIL: fixture mutation committed, subsequent provider count query failed:", exc.stderr.strip(), "post-mutation main-loop idle observed:", idle, file=sys.stderr)
    print(f"DIAGNOSTIC: extent={expected_count}; wall={time.monotonic()-start:.3f}s; provider CPU={(cpu_ticks(pid)-ticks)/os.sysconf('SC_CLK_TCK'):.3f}s",file=sys.stderr)
    if recovery:
        output=worker.communicate(timeout=4)[0]
        print(output,end="")
        assert worker.returncode==0 and "1 passed; 0 failed" in output
        assert (lab/"stall-retired").exists()
        assert not idle
        assert ast.literal_eval(call(DBUS,"/org/freedesktop/DBus",DBUS+".GetId"))[0]==bus_id
        assert call(DBUS,"/org/freedesktop/DBus",DBUS+".NameHasOwner",dest)=="(true,)"
        print("PASS: reproduced original GTK long-line failure; independent native owner retired while same provider and bus survived. Provider remote drain not established.")
        sys.exit(0)
    if diagnose and shutil.which("eu-stack"):
        # Diagnostic only AFTER the original failed query. No core dump,
        # content reads, or changed acceptance deadline.
        try:
            assert Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()[19]==born
            result=subprocess.run(["eu-stack","-1","-n","20","-m","-p",str(pid)],
                capture_output=True,text=True,timeout=3)
            print(f"FIXTURE stack diagnostic exit={result.returncode}",file=sys.stderr)
            for line in result.stdout.splitlines():
                if line.startswith("#"):
                    print(re.sub(r"0x[0-9a-fA-F]+","<address>",line),file=sys.stderr)
            if result.returncode!=0: print("Incomplete stack sample",file=sys.stderr)
        except (OSError,subprocess.TimeoutExpired,AssertionError) as sample_error:
            print("Fixture stack sample unavailable:",type(sample_error).__name__,file=sys.stderr)
    raise
if recovery: raise AssertionError("original GTK stall not reproduced; recovery test inconclusive")
after,=ast.literal_eval(call(dest,path,TEXT+".GetText",0,4))
assert after=="\u05d0\U0001f642b\u0301" and after!=before
print(f"PASS: actual GTK same-object, same-length mutation ({expected_count} scalars); independent fixture revision journal and changed original range")
