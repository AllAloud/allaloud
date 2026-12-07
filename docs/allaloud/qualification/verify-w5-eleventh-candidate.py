"""Verify D0 eleventh-candidate scoped qualification; no runtime or oracle mutation."""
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
eleventh="06ed16672df4b7aa38647104d86d76d5b82e5968"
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
for r,pin in ((47842275225,eleventh),):
    meta=read(evidence/str(r)/"run.json")
    assert meta["id"]==r and meta["head_sha"]==pin and meta["run_attempt"]==1 and meta["conclusion"]=="failure"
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
            assert all(x["status"]=="passed" for x in entries) if arch=="x64" or suite!="TextReview" else collections.Counter(x["status"] for x in entries)=={"passed":25,"failed":1,"not-reached":13}
            item["suites"][suite]={"passed":len(entries),"case_ids":list(actual)}
            if suite=="TextReview":
                events=event_records(p.parent/"fixture-events.jsonl")
                snaps={x["event_id"]:x for x in events if x["kind"]=="snapshot"}
                pid=read(p.parent/"fixture-process.json")["pid"]
                used=set()
                for case,(wanted,start,length) in expected.items():
                    if actual[case]["status"]!="passed":continue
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
                assert len(used)==len(snaps)==(27 if arch=="x64" else 18)
                assert not any(x["kind"]=="unexpected-change" for x in events)
                for n in ("delete","paste") if arch=="x64" else ():
                    assert "no matching success announcement" in actual[f"text-review-ordinary-readonly-{n}-feedback"]["detail"]
                for n in ("backspace","undo","paste") if arch=="x64" else ():
                    assert "fresh matching reader feedback" in actual[f"text-review-ordinary-{n}-feedback"]["detail"]
                item["snapshots"]=len(used)
        receipt["architectures"][arch]=item
    runs.append(receipt)
import struct,zipfile,tomllib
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
common=run(47842244996,eleventh,"success")
assert collections.Counter(j["conclusion"] for j in common["jobs"])=={"success":8,"skipped":1}
spec=run(47842260678,eleventh,"success")
assert git("rev-parse",eleventh+"^").decode().strip()=="33f087fb0f5979ed3fdbfd19d10deac27e3beba9"
assert git("diff","--name-only",eleventh+"^",eleventh).decode().strip()=="Cargo.lock"
old=tomllib.loads(git("show",eleventh+"^:Cargo.lock").decode())
new=tomllib.loads(git("show",eleventh+":Cargo.lock").decode())
a=next(p for p in old["package"] if p["name"]=="serde_json")
b=next(p for p in new["package"] if p["name"]=="serde_json")
assert a["version"]=="1.0.154" and b["version"]=="1.0.157"
assert {k:v for k,v in a.items() if k not in ("version","checksum")}=={k:v for k,v in b.items() if k not in ("version","checksum")}
old["package"]=[b if p is a else p for p in old["package"]]
assert old==new
lock=digest(git("show",eleventh+":Cargo.lock"))
assert lock=="cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0"
audit=evidence/"47842244996/audit.log"
assert "3fb8d8a3cefedbe6f98a6ecea0b2af55080e800b" in audit.read_text()
assert "1 vulnerability found!" not in audit.read_text()
text=run(47842275225,eleventh,"failure")
d=evidence/"47842275225/text-review-arm64/TextReview"
events=event_records(d/"fixture-events.jsonl")
assert events[-1]["kind"]=="focus" and events[-1]["control"]=="readonly"
fg=event_records(d/"foreground.jsonl")
assert any(x.get("action")=="dismiss-known-start-or-search" and (x.get("foreground") or {}).get("process")=="SearchHost" for x in fg)
assert any((x.get("foreground") or {}).get("process")=="explorer" for x in fg)
text["arm64_failure"]={"failed_case":"text-review-readonly","passed":25,"not_reached":13,"last_fixture_event":events[-1],"foreground_sha256":sha(d/"foreground.jsonl"),"scope":"Readonly focus delivered, missing expected snapshot; foreground SearchHost then explorer observed; no causal attribution to dependency or runtime. Preserve failure."}
win="45cd7957a77b54453de85c7a120f2637a4110a84"
small="773ac94f92577ae717ba88b8625e3735c5353bba"
failed="59506104e52c4a63450a44f931a875e1e7b5093e"
patched="edb7140469d0a0e35c5e4cfc7e0e42f49b2e218e"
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
for arch,aid,proofid,smallid,failid in (("arm64",16053798662,16053263268,16052194065,16052808373),("x64",16053782214,16054326205,16054455803,16052706859)):
    a,z=getzip(47805412741,aid,f"windows-native-test-only-edge-{arch}-{win}",win)
    proof,w=getzip(47805412741,proofid,f"edge-native-and-wrapper-evidence-{arch}",win)
    ss,sz=getzip(47806137505,smallid,f"edge-small-refetch-evidence-{arch}",small)
    ff,fz=getzip(47804005951,failid,f"edge-native-and-wrapper-evidence-{arch}",failed)
    with z,w,sz,fz:
        assert set(z.namelist())=={"build-manifest.json","okur.exe","edge-native-document.txt","ps51-receipt.json","run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"}
        m=json.loads(z.read("build-manifest.json"))
        r=json.loads(z.read("ps51-receipt.json").decode("utf-8-sig"))
        assert m["source"]==win and m["common"]=="f1d3f8ab2f951f9946c865421710dacf3b6d6976" and m["architecture"]==arch
        assert m["build"]==m["source_gates"]==m["browser_native_tests"]=="passed" and m["native_execution"]=="not-run" and m["browser"]=="edge"
        assert digest(git("show",win+":Cargo.lock"))==m["cargo_lock_sha256"].lower()!=lock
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
        assert all(x in large for x in ("expected=5000","first=Some(1086) last=Some(5000) max=Some(5000)","nodes=10001","fields=5001","windows=5000 pages=20002","peak_observed_cache=1235457","test result: ok. 2 passed; 0 failed"))
        sl=sz.read("edge-small-refetch.txt").decode()
        assert all(x in sl for x in ("native_acquisitions=1 writer_busy=4 exact_full_text=true original_end=true cache_and_ingress_baseline=true","test result: ok. 1 passed; 0 failed"))
        fl=fz.read("edge-native-document.txt").decode()
        assert "unsupported owned rich role: msaa=15 ia2=15 depth=1 children=1086" in fl and "1 passed; 1 failed" in fl
        bundles[arch]={"archive":a,"proof":proof,"small_original_handoff":ss,"previous_failed_partial_root":ff,"files":{n:{"bytes":len(z.read(n)),"sha256":digest(z.read(n))} for n in z.namelist()},"wrapper_cases":7,"native_document_tests":2,"separate_small_handoff_tests":1,"scope":"Historical vulnerable lock, no founder use; no actual reader speech"}
assert git("rev-parse",patched+"^").decode().strip()==eleventh
assert digest(git("show",patched+":Cargo.lock"))==lock
assert not git("diff",eleventh,patched,"--","crates/okur-core","crates/okur-runtime/src/host.rs","crates/okur-runtime/src/events/document_publication/tests/review_tests/rich_pipeline/committed_reading.rs","tests/windows/independent_oracles.py","tests/windows/test_independent_oracles.py")
p=git("show",patched+":crates/okur-windows/src/native_traversal_fixture/acknowledged.rs")
assert b"fn edge_ia2_small_original_handoff_refetch" not in p
assert b"fn edge_ia2_small_original_handoff_refetch" in git("show",small+":crates/okur-windows/src/native_traversal_fixture/acknowledged.rs")
pending=run(47879841560,patched)
assert any(j["name"]=="RustSec advisories" and j["conclusion"]=="success" for j in pending["jobs"])
smallpatched="bf48f698e0263151d6446eb39e444e1f1098233e"
assert git("rev-parse",smallpatched+"^").decode().strip()==patched
assert not git("diff",small,smallpatched,"--","crates/okur-windows/src/native_traversal_fixture/acknowledged.rs")
assert digest(git("show",smallpatched+":Cargo.lock"))==lock
smallpending=run(47880159829,smallpatched)
textsuccessor="dca81f36002b7579de9a2e971b8c6e2541f76125"
assert not git("diff",eleventh,textsuccessor,"--","crates","Cargo.lock")
textpending=[run(r,textsuccessor) for r in (47880382300,47880389477,47880396492)]
receipt={"patched_small_handoff":smallpending,"text_focus_successor":textpending,"common":common,"openspec":spec,"patched_lock_sha256":lock,"audit_log_sha256":sha(audit),"native_text":text,"text_runs":runs,"historical_edge_runs":[run(47805412741,win,"success"),run(47806137505,small,"success"),run(47804005951,failed,"failure")],"historical_edge_bundles":bundles,"patched_edge":pending,"patched_edge_audit_sha256":sha(evidence/"47879841560/audit.log"),"patched_edge_scope_gap":"Separate small original-handoff test absent from main build; now separately dispatched bf48f698, same test source and patched lock. No pass transfer; native results and sealed rebuild pending at inspection.","release":"HOLD"}
(out/"w5-eleventh-candidate-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("PASS exact lock-only security fix, 88 native diagnostic hashes, 45 snapshots; 114 passed / 1 failed / 13 not reached; historical Edge archives and 14 wrapper cases, 6 document tests; patched Edge pending")
