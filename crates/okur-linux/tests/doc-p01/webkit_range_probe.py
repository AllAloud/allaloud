"""Direct bounded structural calls against an actual WebKitGTK accessibility provider."""
import ast
import re
import subprocess
import time
from collections import Counter

DBUS="org.freedesktop.DBus"
ACC="org.a11y.atspi.Accessible"
TEXT="org.a11y.atspi.Text"
REG="org.a11y.atspi.Registry"
ROOT="/org/a11y/atspi/accessible/root"
def call(dest,path,method,*args):
    return subprocess.run(["gdbus","call","--session","--timeout","2","--dest",dest,
        "--object-path",path,"--method",method,*map(str,args)],capture_output=True,
        text=True,check=True).stdout.strip()
def count(dest,path,interface,name):
    return int(re.search(r"(\d+)>",call(dest,path,DBUS+".Properties.Get",interface,name)).group(1))
def children(dest,path):
    n=count(dest,path,ACC,"ChildCount")
    if n>64: raise RuntimeError("unexpected fixture width")
    return [ast.literal_eval(call(dest,path,ACC+".GetChildAtIndex",i).replace("objectpath ",""))[0] for i in range(n)]
deadline=time.monotonic()+12
# Stable AT-SPI role ordinals, checked against installed atspi-constants.h.
HEADING,LINK,PARAGRAPH,DOCUMENT_WEB=83,88,73,95
last=Counter()
while time.monotonic()<deadline:
    roles=Counter()
    paragraphs=[]
    try:
        stack=children(REG,ROOT)
        seen=set()
        while stack:
            dest,path=stack.pop()
            if (dest,path) in seen: raise RuntimeError("fixture cycle")
            seen.add((dest,path))
            if len(seen)>64: raise RuntimeError("unexpected fixture size")
            role,=ast.literal_eval(call(dest,path,ACC+".GetRoleName"))
            number,=ast.literal_eval(call(dest,path,ACC+".GetRole").replace("uint32 ",""))
            roles[(role,number)]+=1
            if number==PARAGRAPH: paragraphs.append((dest,path))
            stack.extend(children(dest,path))
        last=roles
        counts=Counter()
        for (_,number),value in roles.items(): counts[number]+=value
        if counts[HEADING]==3 and counts[LINK]==3 and counts[DOCUMENT_WEB]==1:
            ordinary=0
            for dest,path in paragraphs:
                length=count(dest,path,TEXT,"CharacterCount")
                if length==4:
                    text,=ast.literal_eval(call(dest,path,TEXT+".GetText",0,4))
                    assert text=="\u05d0\U0001f642a\u0301"
                    ordinary+=1
            assert ordinary==3
            empty_names=sum(v for (r,_),v in roles.items() if not r)
            print(f"PASS: actual WebKitGTK indexed acquisition: {sum(roles.values())} objects, 3 headings, 3 links, 3 Unicode paragraphs; {empty_names} empty role names, numeric roles verified")
            break
    except subprocess.CalledProcessError:
        pass
    time.sleep(.2)
else:
    raise RuntimeError(f"WebKit accessibility structure not established: {dict(last)}")

