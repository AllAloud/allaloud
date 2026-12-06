"""Verify D0 fourth-candidate scoped qualification; no runtime or oracle mutation."""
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


fourth="4a326aa67ef4c3ee65fbed9b04ca7060a760d330"
text_runs=[]
for r,pin,outcome in (
    (47686932985,"3952a779faea0844579547b0ac8eac8857cf03e8","failure"),
    (47687395843,"b6baaaa64cc40da260de8c05233fb5ca37cc2190","failure"),
    (47688096047,"298845b9af323e299d0add56d1d47c77d4ce3406","success"),
    (47692748195,fourth,"success"),
    (47686916202,"4f41ee456b60d2ae8f0b621e3062f6dd7961d35d","failure"),
):
    rec=run(r,pin,outcome)
    rec["architectures"]={}
    plan=json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    for arch,machine in archs.items():
        name=("app-effects-" if r==47686916202 else "text-review-")+arch
        d=evidence/str(r)/name
        m,item=manifest(d,pin,r,arch)
        item["artifact"]=artifact(r,name,pin)
        item["suites"]={}
        for p in sorted(d.glob("*/live-results.json")):
            suite=p.parent.name
            entries=[x for x in read(p) if x["status"]!="info"]
            actual={x["name"]:x for x in entries}
            assert len(actual)==len(entries) and set(actual)==set(plan[suite]), (r,arch,suite)
            item["suites"][suite]={"counts":dict(collections.Counter(x["status"] for x in entries)),
                "results":[{"name":x["name"],"status":x["status"],"detail":x["detail"],"metrics":x.get("metrics",{})} for x in entries]}
            if outcome=="success": assert all(x["status"]=="passed" for x in entries)
            if suite!="TextReview": continue
            events=event_records(p.parent/"fixture-events.jsonl")
            snaps={x["event_id"]:x for x in events if x["kind"]=="snapshot"}
            pid=read(p.parent/"fixture-process.json")["pid"]
            used=set()
            for case,(wanted,start,length) in expected.items():
                if actual[case]["status"]!="passed": continue
                metrics=actual[case]["metrics"]
                ev=snaps[metrics["fixture_event_id"]]
                assert ev["pid"]==pid and ev["event_id"] not in used
                used.add(ev["event_id"])
                state=json.loads(ev["value"])
                assert state["text"]==wanted and units(wanted)==metrics["text_utf16"]
                assert state["start_utf16"]==metrics["start_utf16"] and state["length_utf16"]==metrics["length_utf16"]
                if start is not None:
                    assert state["start_utf16"]==start and state["length_utf16"]==length
                    assert state["selected"]==wanted.encode("utf-16-le")[start*2:(start+length)*2].decode("utf-16-le")
            item["snapshots_rechecked"]=len(used)
            assert len(used)==len(snaps)
            item["clipboard_key_events"]=[x["value"] for x in events if x["kind"]=="clipboard-key-down"]
            item["clipboard_feedback"]=[x["text"] for x in event_records(p.parent/"speech.jsonl") if "clipboard" in x.get("text","").lower()]
            if r in (47688096047,47692748195):
                assert item["clipboard_key_events"]==["C","X","V"]
            if r==47686932985 and arch=="arm64":
                assert actual["text-review-copy"]["status"]=="failed" and any("Copied selection" in x for x in item["clipboard_feedback"])
        rec["architectures"][arch]=item
    text_runs.append(rec)
host=run(47689297891,"8b5e37a2186d017f5afeb2f71a0bee44ef789fb0","failure")
host["classification"]="FAIL: actual executable owner synthesis/disconnection; exact failing operation and endpoint availability unproven. Physical acoustic acceptance NOT RUN."
host["logs"]=[]
for j in host["jobs"]:
    p=evidence/"47689297891"/f'{j["id"]}.log'
    data=p.read_text()
    assert 'native reading owner: SynthesisFailed("0x8004503A")' in data
    assert "Native reading qualification: Disconnected" in data and "Process completed with exit code 1" in data
    host["logs"].append({"job":j["id"],"sha256":sha(p),"observations":["SynthesisFailed(\"0x8004503A\")","Disconnected","exit 1"]})
assert read(evidence/"47689297891/artifacts.json")["total_count"]==0
maclog=git("show","beae9b80:tests/macos/qualification-host-preview3-28dbb20e.txt")
assert b"29 passed; 0 failed" in maclog and b"1 passed; 0 failed" in maclog
assert b"Mac-only cfg is not compiled or executed" in maclog
assert not git("diff","c8410b52","28dbb20e","--","crates/okur-core","crates/okur-runtime")
mac={"receipt_sha":"beae9b80dd669666498e32df94f505b5cd6e0dd7","candidate":"28dbb20ead24d1f938e7e8606a3da08a3390d112","log_sha256":digest(maclog),"portable_tests":29,"caller_thread_tests":1,"native_mac":"NOT RUN","lock_delta_sha256":digest(git("diff","c8410b52","28dbb20e","--","Cargo.lock"))}
L=root.parent/"allaloud-linux-native-migration/target/qualification-evidence"
linux={"receipt_sha":"a7563abb9b3de867dc6c2ccedd8010e99c663abb","driver_source":"b6502bf85ea984b41f600077d9de7762a5c82f8b","hashes":{}}
known={"lifecycle-daemon-qualified":"e375ca15ed7a6bbd1ac15cf55a3e370b42a413385627187fb377f9059f52ce6e",
"lifecycle-daemon-full-native.log":"fbb491347f6e7acb2b968b5bb701de93d8e6596eb30ed55cd518af30fc5aa5b7",
"lifecycle-daemon-full-runtime.log":"69b2d9abb20fb93c34752c5a3764490fb7277fa19af75b7898b5aa14e1a884d3",
"actual-driver-okur_linux":"c48649bed5ff37477b8812f14c0f0124b48c20d426ec1956d165457000670c19",
"actual-driver-okur_linux_model":"51ec341eeed4618781e1096e459e1c005b3def5482c17559b6062733aa0a42a8"}
for name,h in known.items():
    assert sha(L/name)==h
    linux["hashes"][name]=h
for name,count in (("lifecycle-daemon-full-runtime.log",213),("actual-driver-unit.log",20),("actual-driver-model.log",86)):
    assert f"test result: ok. {count} passed; 0 failed;" in (L/name).read_text()
    linux["hashes"][name]=sha(L/name)
native=(L/"lifecycle-daemon-full-native.log").read_text()
assert sum(int(x) for x in re.findall(r"test result: ok\. (\d+) passed; 0 failed;",native))==17
driver_count=0
for name in ("actual-driver-passive.log","actual-driver-launcher.log","actual-driver-xres-linked.log","actual-driver-bus-loss.log","actual-driver-gtk-recovery.log","private-ssip-first.log","gtk-practical-regressions.log","webkit-practical.log","terminal-practical.log"):
    s=(L/name).read_text()
    linux["hashes"][name]=sha(L/name)
    driver_count+=sum(int(x) for x in re.findall(r"test result: ok\. (\d+) passed; 0 failed;",s))
assert driver_count==10,driver_count
assert "post-cancel quiet samples=8028" in (L/"private-ssip-first.log").read_text()
assert "remote drain not established" in (L/"actual-driver-gtk-recovery.log").read_text().lower()
linux["counts"]={"lifecycle":17,"runtime":213,"driver":20,"model":86,"native_driver":driver_count}
linux["scope"]="Local isolated owner logs and binary hash checks; private PCM, not physical or W2 tagged output; general positive X11 authority unresolved; GTK long-line failure persists."
ci=run(47692731057,fourth,"success")
spec=run(47692738864,fourth,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
result={"fourth_ci":ci,"fourth_openspec":spec,"native_text_and_app_runs":text_runs,"actual_executable_failure":host,"mac_local":mac,"linux_local":linux,"release_decision":"HOLD"}
(out/"w5-fourth-candidate-receipt.json").write_text(json.dumps(result,indent=2)+"\n")
print("Verified",sum(x["verified_files"] for r in text_runs for x in r["architectures"].values()),"sealed files;",sum(x["snapshots_rechecked"] for r in text_runs for x in r["architectures"].values()),"native snapshots; Linux",linux["counts"])
