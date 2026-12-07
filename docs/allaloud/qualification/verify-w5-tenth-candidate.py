"""Verify D0 tenth-candidate scoped qualification; no runtime or oracle mutation."""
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
import struct
import zipfile
from datetime import datetime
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
tenth="33f087fb0f5979ed3fdbfd19d10deac27e3beba9"
host="398e12ebb0b1a4dc4d5fb1af1e50073f1cc2a8f9"
win="8490956f1f1e320c27df098b3ebcaa6ee257a58c"
common="f1d3f8ab2f951f9946c865421710dacf3b6d6976"
runner="bb77d146c8181c1c07d2ad9c225da97949965f12"
qual="openspec/changes/stabilize-windows-baseline/qualification/"
ci=run(47787549606,tenth,"failure")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":7,"failure":1,"skipped":1}
assert [j["name"] for j in ci["jobs"] if j["conclusion"]=="failure"]==["RustSec advisories"]
spec=run(47787563679,tenth,"success")
hostci=run(47784281693,host,"success")
assert not git("diff","3d788583",tenth,"--","Cargo.lock",".github/workflows/baseline-build.yml")
paths=["crates/okur-runtime/src/host.rs","crates/okur-runtime/src/events/document_publication/tests/review_tests/rich_pipeline/committed_reading.rs"]
assert not git("diff",host,tenth,"--",*paths)
host_logs=[]
for r,j in ((47784281693,146510509377),(47787549606,146521428984)):
    p=evidence/str(r)/f"{j}.log"
    s=p.read_text()
    assert all(n in s for n in ("committed_host_reading_retains_exact_demand_under_writer_contention ... ok","actual_host_startup_exit_requires_original_native_drain_before_source_stop ... ok","311 passed; 0 failed; 3 ignored"))
    host_logs.append({"run":r,"job":j,"log_sha256":sha(p),"runtime":311,"ignored":3,"scope":"Common fixture; actual writer lock and original startup owner, not platform partial native resource drain"})
p=evidence/"47787549606/rustsec-job.log"
s=p.read_text()
s=re.sub(r"\\u001b\[[0-9;]*m|\x1b\[[0-9;]*m","",s)
assert all(x in s for x in ("serde_json","1.0.154","RUSTSEC-2026-0649","Upgrade to >=1.0.157","1 vulnerability found!"))
security={"job":146521429234,"log_sha256":sha(p),"advisory":"RUSTSEC-2026-0649","crate":"serde_json","locked":"1.0.154","patched":">=1.0.157","scope":"Actual CI audit failure; same lock as ninth; exposure not independently characterized; no override or upgrade by W5."}
wrapper=run(47785008823,runner,"success")
orig=run(47781316771,win,"success")
assert git("rev-parse",win+"^").decode().strip()==common
bundles={}
def getzip(r,aid,name,pin):
    a=artifact(r,name,pin)
    p=evidence/str(r)/f"{aid}.zip"
    assert a["id"]==aid and p.stat().st_size==a["size_in_bytes"] and "sha256:"+sha(p)==a["digest"]
    z=zipfile.ZipFile(p)
    assert z.testzip() is None and len(z.namelist())==len(set(z.namelist()))
    return a,z
cases={"completion":"passed-process-pending-independent-review","interruption":"passed-process-pending-independent-review","nonzero":"failed-or-blocked","residual":"fixture-cleanup-unestablished","wrong-digest":"prelaunch-refused","unauthorized":"prelaunch-refused","deadline":"deadline-unestablished-drain"}
for arch,aid,proof_id,oldid in (("arm64",16044301232,16043518257,16041928184),("x64",16044570707,16043163417,16041139881)):
    a,z=getzip(47785008823,aid,f"windows-native-test-only-ps51-{arch}-{runner}",runner)
    proof,w=getzip(47785008823,proof_id,f"ps51-wrapper-only-{arch}",runner)
    old,b=getzip(47781316771,oldid,f"windows-native-test-only-{arch}-{win}",win)
    with z,w,b:
        assert set(z.namelist())=={"build-manifest.json","okur.exe","ps51-receipt.json","run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"}
        m=json.loads(z.read("build-manifest.json"))
        r=json.loads(z.read("ps51-receipt.json").decode("utf-8-sig"))
        assert z.read("ps51-receipt.json")==w.read("ps51-receipt.json")
        assert m["source"]==win and m["common"]==common and m["runner_source"]==runner
        assert m["wrapper_qualification_run"]=="47785008823" and m["original_artifact_id"]==str(oldid)
        assert m["original_archive_sha256"]==old["digest"].split(":")[1]
        assert m["wrapper_receipt_sha256"].lower()==digest(z.read("ps51-receipt.json"))
        assert m["build"]==m["source_gates"]=="passed" and m["native_execution"]=="not-run"
        assert m["acoustic"]==m["physical_input"]=="not-tested"
        assert m["architecture"]==arch and m["target"]==("aarch64" if arch=="arm64" else "x86_64")+"-pc-windows-msvc"
        assert digest(git("show",win+":Cargo.lock"))==m["cargo_lock_sha256"].lower()
        for fn,h in m["fixture_source_sha256"].items():
            assert digest(git("show",win+":"+fn))==h.lower()
        for fn in ("run-prebuilt-native-reading.ps1","windows-prebuilt-native-reading.md"):
            assert z.read(fn)==git("show",runner+":"+qual+fn)
        assert z.read("okur.exe")==b.read("okur.exe")
        assert m["original_runner_sha256"].lower()==digest(b.read("run-prebuilt-native-reading.ps1"))
        assert m["runner_sha256"].lower()==digest(z.read("run-prebuilt-native-reading.ps1"))
        data=z.read("okur.exe")
        machine,imports=pe_imports(data)
        assert machine==archs[arch]==m["pe_machine"]
        assert set(x.lower() for x in imports)==set(x.lower() for x in m["imported_dlls"])
        assert digest(data)==m["executable_sha256"].lower()==r["sealed_exe_sha256"].lower()
        assert r["source"]==win and r["architecture"]==arch and r["interactive"] is True
        assert r["ps_version"].startswith("5.1.") and r["classification"]=="PS5.1 wrapper only; actual reader never executed"
        assert r["runner_sha256"].lower()==m["runner_sha256"].lower()
        assert r["fixture_sha256"].lower()!=m["executable_sha256"].lower()
        assert len(r["cases"])==7 and {x["case"]:x["expected"] for x in r["cases"]}==cases and all(x["result"]=="PASS" for x in r["cases"])
        manifests={}
        for case,code in (("completion",0),("interruption",0),("nonzero",23),("residual",0),("deadline",None)):
            root=f"ps51-runner-only-{arch}/{case}/"
            x=json.loads(w.read(root+"run-manifest.json").decode("utf-8-sig"))
            assert x["source"]==win and x["runner_sha256"].lower()==m["runner_sha256"].lower() and x["executable_sha256"].lower()==r["fixture_sha256"].lower()
            assert x["native_protocol"]==cases[case] and x.get("exit_code")==code and x["log_drain"]=="passed"
            assert x["case"]==("interruption" if case=="interruption" else "completion")
            assert w.read(root+"stdout.txt").strip()==b"benign process fixture stdout" and w.read(root+"stderr.txt").strip()==b"benign process fixture stderr"
            elapsed=(datetime.fromisoformat(x["end_utc"].replace("Z","+00:00"))-datetime.fromisoformat(x["start_utc"].replace("Z","+00:00"))).total_seconds()
            if case=="deadline":assert elapsed>=90
            manifests[case]={"outcome":x["native_protocol"],"exit_code":code,"elapsed_seconds":elapsed,"manifest_sha256":digest(w.read(root+"run-manifest.json"))}
        bundles[arch]={"artifact":a,"proof_artifact":proof,"original_artifact":old,"files":{n:{"bytes":len(z.read(n)),"sha256":digest(z.read(n))} for n in z.namelist()},"wrapper_receipt":r,"benign_manifests":manifests,"unique_imports":sorted(set(x.lower() for x in imports)),"scope":"7 benign wrapper cases PASS. Reader bytes unchanged. Chrome-only native fixture not executed. Prelaunch refusals attested by wrapper receipt; no independent launch receipt in archived proof."}
receipt={"tenth":ci,"openspec":spec,"host":hostci,"host_logs":host_logs,"security_failure":security,"wrapper":wrapper,"resealed_bundles":bundles,"guest_preflight":"D0 reported native ARM64 interactive, PS5.1, SAPI voices/output token, VC runtime, Edge installed/Chrome absent, benign owned child termination; W5 did not access guest. Actual selected MMDevice, real reader stop and independent acoustic observation not established.","release":"HOLD"}
(out/"w5-tenth-candidate-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("Verified both reseals, all 14 benign cases, 10 detailed process manifests, unchanged native executables; host 311 PASS in both runs; tenth RustSec FAIL")
