"""Verify D0 seventh-candidate scoped qualification; no runtime or oracle mutation."""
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
eighth="f1d3f8ab2f951f9946c865421710dacf3b6d6976"
ordinary="46b364c7e185fa813e4f36943f6f1a12aae11a6d"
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
for r,pin in ((47714510427,ordinary),(47776267528,eighth)):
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
test="crates/okur-runtime/src/events/document_publication/tests/review_tests/rich_pipeline/committed_reading/plain.rs"
assert not git("diff","5694c9fd",eighth,"--",test)
assert not git("diff","a34fd244",eighth,"--","Cargo.lock",".github/workflows/baseline-build.yml")
s=(evidence/"47776248007.filtered.log").read_text()
assert "actual_host_plain_owns_refetch_and_terminal_across_polls ... ok" in s
assert "310 passed; 0 failed; 3 ignored;" in s
ci=run(47776248007,eighth,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
spec=run(47776257822,eighth,"success")
components=[run(r,pin,"success") for r,pin in (
    (47714005454,"5694c9fdc3d77c637f05d9c1c5925520577eab4a"),
    (47714505032,ordinary),(47714507611,ordinary))]
windows=run(47714396035,"46f4c38e926a189f1890b266b0404c1297cdcae5","success")
for j in windows["jobs"]:
    steps={s["name"]:s["conclusion"] for s in j["steps"]}
    assert steps["Build explicit executable"]==steps["Native execution explicitly blocked on hosted infrastructure"]==steps["Exact source and architecture gates"]=="success"
assert read(evidence/"47714396035/artifacts.json")["total_count"]==0
windows["scope"]="BUILD ONLY, explicit execution blocked step; no downloadable artifact, native event/dispatch/drain/acoustic evidence."
receipt={"ci":ci,"openspec":spec,"component_ci":components,"windows_build_only":windows,"eighth":eighth,"runs":runs,"host_test_source":git("rev-parse",eighth+":"+test).decode().strip(),"host_test_log_sha256":digest(s.encode()),"release":"HOLD"}
(out/"w5-eighth-candidate-receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")
print("Verified",sum(x["verified_files"] for r in runs for x in r["architectures"].values()),"file hashes;",sum(x["snapshots"] for r in runs for x in r["architectures"].values()),"native snapshots;",sum(s["passed"] for r in runs for x in r["architectures"].values() for s in x["suites"].values()),"assertions; eighth host regression PASS")
print("receipt",sha(out/"w5-eighth-candidate-receipt.json"))
