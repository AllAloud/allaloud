"""Verify D0 seventh-candidate scoped qualification; no runtime or oracle mutation."""
import collections
import csv
import hashlib
import json
import re
import subprocess
from pathlib import Path

root = Path.cwd()
evidence = root.parent / "allaloud-preview-qualification-evidence"
out = root / "docs/allaloud/qualification"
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
seventh="a34fd2441fc5a73a44f71d170b23627bd1deba3d"
ci=run(47712948983,seventh,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
spec=run(47712956862,seventh,"success")
components=[]
for r,pin in ((47709973205,"58ca5b173e7b9d5016c22083d7b69fdfb1b17c48"),(47709666242,"54495df05199067eead4bfca7f36714b7e744e0d"),(47709840757,"af9f555f12c4621f5a6a1c6b0a06c14f7f123c58"),(47709843721,"af9f555f12c4621f5a6a1c6b0a06c14f7f123c58")):
    components.append(run(r,pin,"success"))
host_logs=[]
for r,j in ((47709973205,146274810745),(47709666242,146272149375)):
    p=evidence/str(r)/f"{j}.log"
    s=p.read_text()
    assert "actual_host_plain_owns_refetch_and_terminal_across_polls ... ok" in s
    assert "310 passed; 0 failed; 3 ignored;" in s
    host_logs.append({"run":r,"job":j,"sha256":sha(p),"runtime_passed":310,"ignored":3,"actual_host_plain_test":"PASS"})
paths=["crates/okur-runtime/src/host/committed_reading/plain.rs","crates/okur-runtime/src/events/document_publication/tests/review_tests/rich_pipeline/committed_reading/plain.rs"]
assert not git("diff","58ca5b17",seventh,"--",*paths)
assert not git("diff","1c65c13a",seventh,"--","Cargo.lock",".github/workflows/baseline-build.yml")
source=git("show",seventh+":"+paths[1]).decode()
assert all(x in source for x in ("admission.emergency_stop()","e.completions.is_empty()","charged_bytes, 0","document_cache_usage()","NativeTerminal::Completed","ErrorCode::Busy"))
host_scope={"logs":host_logs,"test_scope":"Actual common FocusRouteDriver and W2 manager with fixture-native receipts; writer Busy, eviction/refetch, exact anchors, stop and balanced charge. Not actual platform synthesizer or physical input."}
runs=[]
for r,pin,prefix,count in (
 (47709846507,"af9f555f12c4621f5a6a1c6b0a06c14f7f123c58","text-review-",44),
 (47712963643,seventh,"text-review-",44),
 (47712971675,seventh,"app-effects-",22),
):
    rec=run(r,pin,"success")
    rec["architectures"]={}
    plan=json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    for arch in archs:
        name=prefix+arch
        d=evidence/str(r)/name
        m,item=manifest(d,pin,r,arch)
        item["artifact"]=artifact(r,name,pin)
        assert len(m["files"])==count
        item["suites"]={}
        for p in sorted(d.glob("*/live-results.json")):
            suite=p.parent.name
            entries=[x for x in read(p) if x["status"]!="info"]
            actual={x["name"]:x for x in entries}
            assert len(actual)==len(entries) and set(actual)==set(plan[suite]),(r,arch,suite)
            assert all(x["status"]=="passed" for x in entries)
            item["suites"][suite]={"passed":len(entries),"results":entries}
            if suite in ("ChromeModes","EdgeModes") and r!=47709846507:
                for key,effect in (("link","linked meadow"),("checkbox","checked true"),("submit","submitted q true")):
                    assert actual[f"web-task-{key}-effect"]["detail"]=="Independent DOM effect: "+effect
            if suite=="Notepad" and r==47712963643:
                assert "untouched sibling" in actual["notepad-save-effect"]["detail"]
                assert "original window restored, exact file and inventory unchanged" in actual["notepad-save-dialog-cancel"]["detail"]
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
                    if start is not None:
                        assert state["start_utf16"]==start and state["length_utf16"]==length
                        assert state["selected"]==wanted.encode("utf-16-le")[start*2:(start+length)*2].decode("utf-16-le")
                assert len(used)==len(snaps)==19
                item["snapshots_rechecked"]=len(used)
                for n in ("text-review-copy-feedback","text-review-cut-feedback"):
                    assert "exact independent native clipboard effect" in actual[n]["detail"]
        rec["architectures"][arch]=item
    runs.append(rec)
host=run(47711067192,"cc8e753e7de6e6cc4ba6155016a01c9624a554b8","failure")
host["logs"]=[]
for j in host["jobs"]:
    p=evidence/"47711067192"/f'{j["id"]}.log'
    s=p.read_text()
    needles=["default render endpoint query failed: Element not found. (0x80070490)","original ISpVoice::GetOutputStream failed: 0x8004503A","active_render_endpoints=0; no system configuration changes","real render endpoint required (no fallback)","Native reading qualification: EventSource"]
    assert all(n in s for n in needles)
    assert any(x["name"]=="Original native active interruption through existing host" and x["conclusion"]=="skipped" for x in j["steps"])
    host["logs"].append({"job":j["id"],"sha256":sha(p),"observed":needles})
host["classification"]="Hosted executable job FAIL; infrastructure prerequisite absent. Actual original dispatch and active interruption NOT RUN/BLOCKED; no acoustic pass, no fallback."
macsrc="b903408c7c39b752b4be7269a14fe597b1a3f208"
assert not git("diff","d7ba822d",macsrc,"--","Cargo.lock","crates/okur-core","crates/okur-runtime")
assert b"fixture_credit_text_fragment_into_exact" in git("show",macsrc+":crates/xa11y/xa11y-macos/src/reader.rs")
mac={"receipt":"85de853e75766271e83662fa0e417707c5a128fa","local_source":macsrc,"scope":"Exact source diff verified; owner reports two extracted pure converter tests. No retained native log, Apple SDK build or native execution independently verified. Independent input/AVSpeech health unresolved."}
import tarfile
base="crates/okur-linux/tests/doc-p01/preview6-native-owner/"
raw=git("show","2d00fa85:"+base+"source-receipt.json")
assert digest(raw)=="bf86d05097ec2690b3c28719395b1ecfcb8399a43ec7339d438ca13f8227376a"
linux=json.loads(raw)
assert digest(git("show","2d00fa85:"+base+"extracted.rs"))==linux["overlay_files"]["crates/okur-runtime/src/events/document_publication/segments/directory/refetch/preview6_native_owner.rs"]
registry=Path("/home/debian/.cargo/registry")
total=0
for c in linux["registry"]:
    name=c["name"]
    p=next((registry/"cache").glob("*/"+name+".crate"))
    assert sha(p)==c["archive_sha256"]
    src=next((registry/"src").glob("*/"+name))
    with tarfile.open(p) as f:
        members=[m for m in f if m.isfile()]
        assert len(members)==c["regular_files_verified"]
        for m in members:
            rel=Path(m.name).relative_to(name)
            assert digest(f.extractfile(m).read())==sha(src/rel),(name,str(rel))
        total+=len(members)
assert total==605
L=root.parent/"allaloud-linux-native-migration/target/qualification-evidence"
p=L/"preview6-stock-complete-check.log"
assert sha(p)=="7d85cbf161a27e5b2fe804268567b16f49a3160c900626dbcfacfa2e66eb3af8"
linux["stock_check_sha256"]=sha(p)
linux["independent_archive_files_verified"]=total
linux["source_receipt_sha256"]=digest(raw)
linux["qualification_scope"]="Six exact archive hashes and 605 corresponding unpacked file hashes checked; stock library log hash verified; patched overlay NOT compiled or executed. No operator approval bypass."
result={"seventh_ci":ci,"seventh_openspec":spec,"components":components,"common_host_attachment":host_scope,"native_runs":runs,"endpoint_failure":host,"mac_local":mac,"linux_local":linux,"release_decision":"HOLD"}
(out/"w5-seventh-candidate-receipt.json").write_text(json.dumps(result,indent=2)+"\n")
print("Verified",sum(x["verified_files"] for r in runs for x in r["architectures"].values()),"diagnostic hashes,",sum(s["passed"] for r in runs for x in r["architectures"].values() for s in x["suites"].values()),"native assertions,",sum(x.get("snapshots_rechecked",0) for r in runs for x in r["architectures"].values()),"snapshots; 605 registry file comparisons; CI",ci["status"],ci["conclusion"])
