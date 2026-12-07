"""Verify D0 ninth-candidate scoped qualification; no runtime or oracle mutation."""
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
ninth="3d788583b7f5971d9ee40cb243d980cdb2903404"
ordinary="41ed1c6f183f48efa3a13616dcd550b218daf495"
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
for r,pin in ((47780122245,ordinary),):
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
import struct
import zipfile
ci=run(47782782934,ninth,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
spec=run(47782795508,ninth,"success")
components=[run(r,pin,"success") for r,pin in (
    (47780111020,ordinary),(47780116877,ordinary),
    (47780014261,"21bed50881ad2ee92ae7a39e848ca93dfaeb5888"))]
assert not git("diff","f1d3f8ab",ninth,"--","Cargo.lock",".github/workflows/baseline-build.yml")
assert not git("diff","f5641ad6",ninth,"--","tests/windows/independent_oracles.py","tests/windows/test_independent_oracles.py")
assert not git("diff",ordinary,ninth,"--","crates/okur-core/src/editing.rs","crates/okur-core/src/engine/cursors.rs","crates/okur-core/src/engine/tests.rs")
assert subprocess.run(["git","merge-base","--is-ancestor","fa2b4ef6",ninth]).returncode==1
failure=run(47779979904,"fa2b4ef64b6fdada6c23f0f4f67dba4fc50eb84b","failure")
p=evidence/"47779979904/146496319614.log"
s=p.read_text()
assert all(n in s for n in ("committed_host_reading_retains_exact_demand_under_writer_contention","committed_reading.rs:841:5","left: Err(Stale)","right: Err(Busy)","310 passed; 1 failed; 3 ignored"))
failure["observed"]={"log_sha256":sha(p),"actual":"Err(Stale)","expected":"Err(Busy)","line":841,"scope":"excluded shared host successor; exact test failure, cause not established"}
win="8490956f1f1e320c27df098b3ebcaa6ee257a58c"
common="f1d3f8ab2f951f9946c865421710dacf3b6d6976"
build=run(47781316771,win,"success")
old=run(47779935538,"cd29b0ff096bcdd24ea2b7cf6a87320d52175d01","success")
assert git("rev-parse",win+"^").decode().strip()==common
qual="openspec/changes/stabilize-windows-baseline/qualification/"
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
bundles={}
for arch,aid in (("arm64",16041928184),("x64",16041139881)):
    name=f"windows-native-test-only-{arch}-{win}"
    a=artifact(47781316771,name,win)
    assert a["id"]==aid
    p=evidence/"47781316771"/f"{aid}.zip"
    assert p.stat().st_size==a["size_in_bytes"] and "sha256:"+sha(p)==a["digest"]
    with zipfile.ZipFile(p) as z:
        assert z.testzip() is None
        assert set(z.namelist())=={"build-manifest.json","okur.exe","run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"} and len(z.namelist())==4
        m=json.loads(z.read("build-manifest.json"))
        target=("aarch64" if arch=="arm64" else "x86_64")+"-pc-windows-msvc"
        assert m["source"]==win and m["common"]==common and m["architecture"]==arch and m["target"]==target
        assert "host: "+target in m["rustc"]
        assert m["build"]==m["source_gates"]=="passed" and m["native_execution"]=="not-run"
        assert m["acoustic"]==m["physical_input"]=="not-tested"
        assert m["github_run_id"]=="47781316771" and m["github_run_attempt"]=="1"
        assert digest(git("show",win+":Cargo.lock"))==m["cargo_lock_sha256"].lower()
        for fn,h in m["fixture_source_sha256"].items():
            assert digest(git("show",win+":"+fn))==h.lower()
        for fn in ("run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"):
            assert z.read(fn)==git("show",win+":"+qual+fn)
        data=z.read("okur.exe")
        machine,imports=pe_imports(data)
        assert machine==archs[arch]==m["pe_machine"]
        assert set(x.lower() for x in imports)==set(x.lower() for x in m["imported_dlls"])
        assert digest(data)==m["executable_sha256"].lower()
        assert digest(z.read("run-prebuilt-native-reading.ps1"))==m["runner_sha256"].lower()
        bundles[arch]={"artifact":a,"files":{n:{"bytes":len(z.read(n)),"sha256":digest(z.read(n))} for n in z.namelist()},"manifest":m,"pe_imports":imports,"native_execution":"NOT RUN","status":"HOLD pending verified PS5.1 compatibility, D0 preflight/slot and actual native proof"}
base="crates/okur-linux/tests/doc-p01/preview6-native-owner/"
linux={}
for fn,h in (("extracted.rs","fea6328c51b01f0753f9d4748dbd90c1672c44eb6df3f97db419efd46216049a"),("source-receipt.json","2aa20cd7674c636aed2c84a4b96c4832a0a7cce6d48da58b8ef3bfd59991d151"),("prepare.py","9747d80d5e6a3c8dd29728eb14b40e22e66e01d89093d2976f0c393d6a08d003")):
    assert digest(git("show","290a90a4:"+base+fn))==h
    linux[fn]=h
source=git("show","290a90a4:"+base+"native-tests.rs")
assert all(x in source for x in (b"fn actual_extracted_owner_retained_range_after_retirement",b"fn actual_extracted_owner_postclaim_setup_refusal",b"drop((transaction, pool))",b"held.text(), Err(Rejection::Stale)"))
linux["scope"]="Source-only hash review; separate tests now present. W3/W2 source/lifetime and health review and authorized execution remain mandatory. No native compile or test."
ps51=run(47784081941,"25c64eed791109d1138ee37c957d8976952e9c1c","failure")
ps51["logs"]=[]
for j in ps51["jobs"]:
    p=evidence/"47784081941"/f'{j["id"]}.log'
    assert "completion unexpected evidence: failed-or-blocked" in p.read_text()
    ps51["logs"].append({"job":j["id"],"sha256":sha(p)})
ps51["scope"]="Benign wrapper-only first completion case failed both architectures; later cases not reached; underlying caught error/manifest not retained, no real reader executed."
startup_successor=run(47784281693,"398e12ebb0b1a4dc4d5fb1af1e50073f1cc2a8f9")
ps51_successor=run(47784395525,"391aa5f493bafad3225eb4c42daeda0d73e71cff","failure")
ps51_successor["architectures"]={}
for arch,j in (("arm64",146510873682),("x64",146510874128)):
    d=evidence/"47784395525"/f"ps51-wrapper-only-{arch}"/f"ps51-runner-only-{arch}"/"completion"
    a=artifact(47784395525,f"ps51-wrapper-only-{arch}","391aa5f493bafad3225eb4c42daeda0d73e71cff")
    m=read(d/"run-manifest.json")
    assert m["source"]==win and m["case"]=="completion"
    assert m["exit_code"] is None and m["native_protocol"]=="failed-or-blocked"
    assert m["runner_sha256"].lower()==bundles[arch]["files"]["run-prebuilt-native-reading.ps1"]["sha256"]
    assert m["executable_sha256"].lower()!=bundles[arch]["files"]["okur.exe"]["sha256"]
    assert (d/"stdout.txt").read_text().strip()=="benign process fixture stdout"
    assert (d/"stderr.txt").read_text().strip()=="benign process fixture stderr"
    p=evidence/"47784395525"/f"{j}.log"
    assert "Exact caught error: Native qualification failed:" in p.read_text()
    ps51_successor["architectures"][arch]={"artifact":a,"manifest":m,"log_sha256":sha(p),"files":{x.name:sha(x) for x in d.iterdir() if x.is_file()}}
ps51_successor["scope"]="First benign completion case failed on both architectures: null exit_code despite both expected redirected streams. Actual reader not executed. Other six cases not reached. Exact process-exit observation correction required; never infer success from streams alone."
receipt={"ps51_successor":ps51_successor,"ps51_wrapper_failure":ps51,"startup_successor":startup_successor,"ci":ci,"openspec":spec,"components":components,"ordinary_native_runs":runs,"excluded_host_failure":failure,"windows_build":build,"superseded_build_hold":old,"windows_bundles":bundles,"linux_source":linux,"mac_source":"b84aa5f9 / c12f6925 local source only; Apple SDK/native not run; normal publication approval and independent native input/route required","release":"HOLD"}
(out/"w5-ninth-candidate-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("Verified 88 diagnostic file hashes, 54 snapshots, 128 native assertions; both sealed Windows archives and PE imports; excluded host failure; ninth CI",ci["status"],ci["conclusion"])
