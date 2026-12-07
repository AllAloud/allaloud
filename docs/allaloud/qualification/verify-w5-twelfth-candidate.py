"""Verify D0 twelfth-candidate scoped qualification; no runtime or oracle mutation."""
import collections
import csv
import hashlib
import json
import re
import subprocess
from pathlib import Path

root = Path.cwd()
evidence = Path(__import__("os").environ.get("W5_EVIDENCE", str(root.parent / "allaloud-preview-qualification-evidence")))
out = Path(__import__("os").environ.get("W5_OUTPUT", str(root / "docs/allaloud/qualification")))
third = "5979e6d732d5881b7639b7299bd0623e4e9689b9"
text_pin = "d0eee05f80e55c840299536b93e5c8be229a0e73"
app_pin = "4f10bb345e5a709b03c4aa0e82f8930f0a72e60c"
archs = {"x64": 34404, "arm64": 43620}

def digest(b):
    return hashlib.sha256(b).hexdigest()

def read(p):
    return json.loads(p.read_text(encoding="utf-8-sig"))

def sha(p):
    return digest(p.read_bytes())

def git(*args):
    return subprocess.check_output(["git", *args])

def run(r, pin, expected=None):
    d = evidence / str(r)
    m = read(d / "run.json")
    assert m["id"] == r and m["head_sha"] == pin and m["run_attempt"] == 1
    j = read(d / "jobs.json")
    assert len(j["jobs"]) == j["total_count"]
    assert all(x["run_id"] == r and x["head_sha"] == pin for x in j["jobs"])
    if expected is not None:
        assert m["status"] == "completed" and m["conclusion"] == expected
    return {"run_id": r, "reader_sha": pin, "attempt": 1, "status": m["status"],
            "conclusion": m["conclusion"], "metadata_sha256": sha(d/"run.json"),
            "jobs": [{"id": x["id"], "name": x["name"], "status": x["status"],
                      "conclusion": x["conclusion"],
                      "steps": [{"name": s["name"], "conclusion": s["conclusion"]} for s in x["steps"]]}
                     for x in j["jobs"]]}

def artifact(run_id, name, pin):
    d = evidence / str(run_id)
    a = [x for x in read(d/"artifacts.json")["artifacts"] if x["name"] == name]
    assert len(a) == 1
    a = a[0]
    assert a["workflow_run"]["id"] == run_id and a["workflow_run"]["head_sha"] == pin
    assert not a["expired"]
    return {k: a[k] for k in ("id","name","digest","size_in_bytes")}

def fingerprint(pin):
    paths = "Cargo.toml Cargo.lock rust-toolchain.toml .cargo .gitattributes crates corpus packaging README.md LICENSE NOTICE tests/windows/build-inputs.ps1 tests/windows/native-artifact.ps1".split()
    lines = git("ls-tree", pin, "--", *paths).decode().splitlines()
    return digest((r"\n".join(lines)+r"\nrelease --locked --bin okur --bin okur-ui --bin okur-lab;incremental=0;schema=2").encode())

def manifest(d, pin, r, arch, expected_compiled=None):
    p = d/"qualification-evidence.json"
    m = read(p)
    assert m["commit"] == pin
    assert m["compiled_commit"] == (expected_compiled or pin)
    assert str(m["run_id"]) == str(r) and str(m["run_attempt"]) == "1"
    assert m["architecture"] == m["os_architecture"] == m["shell_architecture"] == arch
    assert m["machine"] == archs[arch] and m["interactive"] is True
    assert m["build_inputs"] == fingerprint(pin) == fingerprint(m["compiled_commit"])
    for name, h in m["files"].items():
        assert sha(d/name) == h, (r, arch, name)
    return m, {"manifest_sha256": sha(p), "verified_files": len(m["files"]),
               "build_inputs": m["build_inputs"], "compiled_commit": m["compiled_commit"], "executable_hashes": m["executable_hashes"],
               "os_build": m["os_build"], "os_architecture": m["os_architecture"],
               "compiler": m["compiler"], "runner_image": m["image"]}

def event_records(p):
    return [json.loads(x) for x in p.read_text(encoding="utf-8-sig").splitlines() if x.strip()]

# Exact source oracle reviewed: snapshots from independent RichEdit process,
# not reader text logs. Nonempty active endpoint deliberately unknown.
initial = "First line\nA😀é אב نَ\nLast line"
expected = {
    "text-review-start": (initial, 0, 0),
    "text-review-end": (initial, 32, 0),
    "text-review-unicode-select": (initial, 0, 32),
    "text-review-unicode-delete": ("",0,0),
    "text-review-undo": (initial,None,None),
    "text-review-redo": ("",0,0),
    "text-review-replace": ("abcd",4,0),
    "text-review-extend": ("abcd",2,1),
    "text-review-reduce": ("abcd",2,0),
    "text-review-reverse": ("abcd",1,1),
    "text-review-copy": ("abcd",1,1),
    "text-review-cut": ("acd",1,0),
    "text-review-paste": ("abcd",2,0),
    "text-review-delete-forward": ("abd",2,0),
    "text-review-backward-range": ("abd",1,1),
    "text-review-delete-backward": ("ad",1,0),
    "text-review-before-review": ("ad",0,0),
    "text-review-independent-native-state": ("ad",0,0),
    "text-review-readonly": ("Immutable synthetic text",None,None)
}
def units(s):
    return len(s.encode("utf-16-le"))//2
ordinary="dca81f36002b7579de9a2e971b8c6e2541f76125"
expected.update({
"text-review-ordinary-readonly-start":("Immutable synthetic text",0,0),
"text-review-ordinary-readonly-delete-state":("Immutable synthetic text",0,0),
"text-review-ordinary-readonly-paste-state":("Immutable synthetic text",0,0),
"text-review-ordinary-start":("A😀é x",7,0),
"text-review-ordinary-backspace-state":("A😀é ",6,0),
"text-review-ordinary-undo-state":("A😀é x",None,None),
"text-review-ordinary-before-paste":("A😀é x",7,0),
"text-review-ordinary-paste-state":("A😀é xq",8,0),
})
runs=[]
for r,pin in ((47880382300,ordinary),):
    meta=read(evidence/str(r)/"run.json")
    assert meta["id"]==r and meta["head_sha"]==pin and meta["run_attempt"]==1 and meta["conclusion"]=="success"
    plan=json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    receipt={"run":r,"pin":pin,"architectures":{}}
    for arch in archs:
        name="text-review-"+arch
        d=evidence/str(r)/name
        m,item=manifest(d,pin,r,arch)
        item["artifact"]=artifact(r,name,pin)
        assert len(m["files"])==44
        item["suites"]={}
        for p in sorted(d.glob("*/live-results.json")):
            suite=p.parent.name
            entries=[x for x in read(p) if x["status"]!="info"]
            actual={x["name"]:x for x in entries}
            assert len(actual)==len(entries) and set(actual)==set(plan[suite]),(r,arch,suite)
            assert all(x["status"]=="passed" for x in entries)
            item["suites"][suite]={"passed":len(entries),"case_ids":list(actual)}
            if suite=="TextReview":
                events=event_records(p.parent/"fixture-events.jsonl")
                snaps={x["event_id"]:x for x in events if x["kind"]=="snapshot"}
                pid=read(p.parent/"fixture-process.json")["pid"]
                used=set()
                for case,(wanted,start,length) in expected.items():
                    x=actual[case]
                    ev=snaps[x["metrics"]["fixture_event_id"]]
                    assert ev["pid"]==pid and ev["event_id"] not in used
                    used.add(ev["event_id"])
                    state=json.loads(ev["value"])
                    assert state["text"]==wanted and units(wanted)==x["metrics"]["text_utf16"]
                    assert state["start_utf16"]==x["metrics"]["start_utf16"] and state["length_utf16"]==x["metrics"]["length_utf16"]
                    if start is not None:
                        assert state["start_utf16"]==start and state["length_utf16"]==length
                        assert state["selected"]==wanted.encode("utf-16-le")[start*2:(start+length)*2].decode("utf-16-le")
                assert len(used)==len(snaps)==27
                assert not any(x["kind"]=="unexpected-change" for x in events)
                for n in ("delete","paste"):
                    assert "no matching success announcement" in actual[f"text-review-ordinary-readonly-{n}-feedback"]["detail"]
                for n in ("backspace","undo","paste"):
                    assert "fresh matching reader feedback" in actual[f"text-review-ordinary-{n}-feedback"]["detail"]
                item["snapshots"]=len(used)
        receipt["architectures"][arch]=item
    runs.append(receipt)
import struct,zipfile
def pe_imports(data):
    assert data[:2]==b"MZ"
    off=struct.unpack_from("<I",data,0x3c)[0]
    assert data[off:off+4]==b"PE\0\0"
    machine,count,_,_,_,opt_size,_=struct.unpack_from("<HHIIIHH",data,off+4)
    opt=off+24
    assert struct.unpack_from("<H",data,opt)[0]==0x20b
    assert opt_size>=128
    rva,size=struct.unpack_from("<II",data,opt+120)
    sections=[]
    for i in range(count):
        sec=opt+opt_size+40*i
        vs,va,raw_size,raw=struct.unpack_from("<IIII",data,sec+8)
        sections.append((va,vs,raw,raw_size))
    def offset(r):
        for va,vs,raw,raw_size in sections:
            if va<=r<va+raw_size:
                return raw+r-va
        raise ValueError("RVA not in raw section")
    pos=offset(rva)
    imports=[]
    for i in range(size//20+1):
        desc=struct.unpack_from("<IIIII",data,pos+i*20)
        if not any(desc):
            return machine,sorted(imports,key=str.lower)
        name=offset(desc[3])
        end=data.index(b"\0",name)
        imports.append(data[name:end].decode("ascii"))
    raise ValueError("Unterminated import table")
common="06ed16672df4b7aa38647104d86d76d5b82e5968"
win="edb7140469d0a0e35c5e4cfc7e0e42f49b2e218e"
small="bf48f698e0263151d6446eb39e444e1f1098233e"
lock="cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0"
qual="openspec/changes/stabilize-windows-baseline/qualification/"
def getzip(r,aid,name,pin):
    a=artifact(r,name,pin)
    p=evidence/str(r)/f"{aid}.zip"
    assert a["id"]==aid and p.stat().st_size==a["size_in_bytes"] and "sha256:"+sha(p)==a["digest"]
    z=zipfile.ZipFile(p)
    assert z.testzip() is None and len(z.namelist())==len(set(z.namelist()))
    return a,z
cases={"completion":"passed-process-pending-independent-review","interruption":"passed-process-pending-independent-review","nonzero":"failed-or-blocked","residual":"fixture-cleanup-unestablished","wrong-digest":"prelaunch-refused","unauthorized":"prelaunch-refused","deadline":"deadline-unestablished-drain"}
bundles={}
for arch,aid,proofid,smallid in (("arm64",16088367581,16086773624,16087945936),("x64",16086319267,16088052625,16088075575)):
    a,z=getzip(47879841560,aid,f"windows-native-test-only-edge-{arch}-{win}",win)
    proof,w=getzip(47879841560,proofid,f"edge-native-and-wrapper-evidence-{arch}",win)
    ss,sz=getzip(47880159829,smallid,f"edge-small-refetch-evidence-{arch}",small)
    with z,w,sz:
        assert set(z.namelist())=={"build-manifest.json","okur.exe","edge-native-document.txt","ps51-receipt.json","run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"}
        m=json.loads(z.read("build-manifest.json"))
        r=json.loads(z.read("ps51-receipt.json").decode("utf-8-sig"))
        assert m["source"]==win and m["common"]==common and m["architecture"]==arch
        assert m["build"]==m["source_gates"]==m["browser_native_tests"]=="passed" and m["native_execution"]=="not-run" and m["browser"]=="edge"
        assert digest(git("show",win+":Cargo.lock"))==m["cargo_lock_sha256"].lower()==lock
        for fn,h in m["fixture_source_sha256"].items(): assert digest(git("show",win+":"+fn))==h.lower()
        for fn in ("run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"): assert z.read(fn)==git("show",win+":"+qual+fn)
        data=z.read("okur.exe")
        machine,imports=pe_imports(data)
        assert machine==archs[arch]==m["pe_machine"]
        assert set(x.lower() for x in imports)==set(x.lower() for x in m["imported_dlls"])
        assert digest(data)==m["executable_sha256"].lower()==r["sealed_exe_sha256"].lower()
        assert digest(z.read("run-prebuilt-native-reading.ps1"))==m["runner_sha256"].lower()==r["runner_sha256"].lower()
        assert z.read("ps51-receipt.json")==w.read("ps51-receipt.json")
        assert z.read("edge-native-document.txt")==w.read("edge-native-document.txt")
        assert digest(z.read("ps51-receipt.json"))==m["wrapper_receipt_sha256"].lower()
        assert digest(z.read("edge-native-document.txt"))==m["browser_receipt_sha256"].lower()
        assert r["source"]==win and r["architecture"]==arch and r["browser"]=="edge" and r["fixture_sha256"].lower()!=m["executable_sha256"].lower()
        assert len(r["cases"])==7 and {x["case"]:x["expected"] for x in r["cases"]}==cases and all(x["result"]=="PASS" for x in r["cases"])
        for case,code in (("completion",0),("interruption",0),("nonzero",23),("residual",0),("deadline",None)):
            root=f"ps51-runner-only-{arch}/{case}/"
            x=json.loads(w.read(root+"run-manifest.json").decode("utf-8-sig"))
            assert x["native_protocol"]==cases[case] and x.get("exit_code")==code and x["log_drain"]=="passed"
            assert x["executable_sha256"].lower()==r["fixture_sha256"].lower()
            assert w.read(root+"stdout.txt").strip()==b"benign process fixture stdout" and w.read(root+"stderr.txt").strip()==b"benign process fixture stderr"
        large=z.read("edge-native-document.txt").decode()
        assert all(x in large for x in ("expected=5000","last=Some(5000) max=Some(5000)","nodes=10001","fields=5001","windows=5000 pages=20002","peak_observed_cache=1235457","test result: ok. 2 passed; 0 failed"))
        sl=sz.read("edge-small-refetch.txt").decode()
        assert all(x in sl for x in ("native_acquisitions=1 writer_busy=4 exact_full_text=true original_end=true cache_and_ingress_baseline=true","test result: ok. 1 passed; 0 failed"))
        bundles[arch]={"archive":a,"proof":proof,"small_original_handoff":ss,"files":{n:{"bytes":len(z.read(n)),"sha256":digest(z.read(n))} for n in z.namelist()},"wrapper_cases":7,"native_document_tests":2,"separate_small_handoff_tests":1,"scope":"Patched lock and scoped native document/benign wrapper pass; superseded for guest use by required startup-finalization successor; actual reader speech NOT RUN"}
from datetime import datetime
focus={}
for arch in archs:
    d=evidence/"47880382300"/f"text-review-{arch}"/"TextReview"
    ev=event_records(d/"fixture-events.jsonl")
    pid=read(d/"fixture-process.json")["pid"]
    speech=event_records(d/"speech.jsonl")
    debug=(d/"reader-debug.txt").read_text(encoding="utf-8-sig")
    assert not any(x["kind"]=="unexpected-change" for x in ev)
    assert not (d/"text-focus-refusals.jsonl").exists()
    focus[arch]=[]
    for control,label in (("readonly","Synthetic readonly editor"),("plain","Synthetic ordinary editor")):
        events=[x for x in ev if x["kind"]=="focus" and x["control"]==control and x["pid"]==pid]
        assert len(events)==1
        event=events[0]
        matches=[x for x in speech if x.get("kind")=="speak" and label in x["text"] and x["t_ms"]>=event["t_ms"]]
        assert len(matches)==1
        line=[x for x in debug.splitlines() if f'focus event role=Edit name=Some("{label}")' in x]
        assert len(line)==1
        stamp=datetime.fromisoformat(line[0].split()[0].replace("Z","+00:00")).timestamp()*1000
        assert abs(stamp-matches[0]["t_ms"])<100
        focus[arch].append({"control":control,"event_id":event["event_id"],"fixture_ms":event["t_ms"],"speech_ms":matches[0]["t_ms"],"publication_and_speech_log_match":True})
    assert [x["value"] for x in ev if x["kind"]=="ordinary-edit-key" and x["control"]=="readonly"]==["Delete","Back","Delete","Ctrl+V"]
assert not git("diff",common,ordinary,"--","crates","Cargo.lock")
ci=run(47880389477,ordinary,"success")
spec=run(47880396492,ordinary,"success")
native=run(47880382300,ordinary,"success")
edgeci=run(47879841560,win,"success")
smallci=run(47880159829,small,"success")
startup="6295b6639d0ccc0daec626995596e385c8bb7f1c"
startupci=run(47881805586,startup,"success")
starts={}
test_names=["original_preflight_drop_joins_unstarted_worker","original_preflight_revoked_before_launch_does_not_exercise","original_preflight_stop_closes_start_channel_and_joins","original_preflight_timeout_retains_handle_and_sticky_failure","original_preflight_worker_failure_stays_failure_after_join"]
for arch,aid in (("arm64",16086168957),("x64",16088861407)):
    a,z=getzip(47881805586,aid,f"native-startup-finalization-evidence-{arch}",startup)
    with z:
        assert z.namelist()==["native-startup-finalization.txt"]
        b=z.read(z.namelist()[0]);s=b.decode()
        assert all(x+" ... ok" in s for x in test_names)
        assert "5 passed; 0 failed; 0 ignored" in s
        starts[arch]={"artifact":a,"log_sha256":digest(b),"tests":test_names,"scope":"Benign original worker/start channel, not actual speech or native backing drain"}
final="1e693f8643b11be62dc82538fbdd44097bb24187"
assert git("rev-parse",final+"^").decode().strip()==common
assert digest(git("show",final+":Cargo.lock"))==lock
assert git("diff","--name-only",startup,final).decode().strip()==".github/workflows/windows-native-reading-executable.yml"
pending=run(47884188638,final)
assert any(j["name"]=="RustSec advisories" and j["conclusion"]=="success" for j in pending["jobs"])
linuxbase="crates/okur-linux/tests/doc-p01/preview6-native-owner/"
linux={}
for fn,h in (("source-receipt.json","bcdf6364291113083c7e6a4ee1a2f5e63afbf5aae16697b720ca71899c6e9d39"),("extracted.rs","a7e1847b4e731885ff74b8880974d7c11473e1367b2ddb1e9a2e2b8803314283")):
    assert digest(git("show","f7584419:"+linuxbase+fn))==h
    linux[fn]=h
lr=json.loads(git("show","f7584419:"+linuxbase+"source-receipt.json"))
assert lr["reference"]==common and lr["original_lock"]==lock and lr["overlay_files"]["Cargo.lock"]=="b4db7cd8cac8b59b2e110961b08a740d60bdf4481ec2035ff902552a41f7204f"
assert digest(git("show","44ed4ac6:Cargo.lock"))=="0aa8e2babe91fe4cf23fa148358131477c84fc9f3c7213135db350c26f7e17b4"
receipt={"common":common,"native_text":native,"text_runs":runs,"text_focus":focus,"text_ci":ci,"text_spec":spec,"edge_ci":edgeci,"small_handoff_ci":smallci,"edge_bundles":bundles,"startup_ci":startupci,"startup_cases":starts,"final_candidate":pending,"final_audit_log_sha256":sha(evidence/"47884188638/audit.log"),"linux_source":linux,"mac_source_lock":"0aa8e2babe91fe4cf23fa148358131477c84fc9f3c7213135db350c26f7e17b4","release":"HOLD"}
(out/"w5-twelfth-candidate-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("Verified secure Edge 6 document tests + 14 wrapper cases; 132 native text assertions, 88 hashes and 54 snapshots; 4 focus transitions; 10 startup tests. Final candidate",pending["status"],pending["conclusion"])
