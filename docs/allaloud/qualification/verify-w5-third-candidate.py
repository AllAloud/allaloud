"""Verify D0 third-candidate scoped qualification; no runtime or oracle mutation."""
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

text_runs = []
for r, pin in ((47683230277,text_pin),(47685500261,third)):
    receipt = run(r,pin,"success")
    plan = json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    receipt["architectures"] = {}
    for arch, machine in archs.items():
        d = evidence/str(r)/("text-review-"+arch)
        m, item = manifest(d,pin,r,arch)
        item["artifact"] = artifact(r,"text-review-"+arch,pin)
        item["suites"] = {}
        item["independently_rechecked_snapshots"] = []
        assert len(m["files"]) == 44
        for suite in ("TextReview","Protected","Notepad","ChromeModes"):
            folder = d/suite
            results = read(folder/"live-results.json")
            actual = {x["name"]:x for x in results if x["status"]!="info"}
            assert len(actual) == sum(x["status"]!="info" for x in results)
            assert set(actual) == set(plan[suite])
            assert all(x["status"]=="passed" for x in actual.values())
            item["suites"][suite] = {"passed":len(actual),"cases":list(actual),
                                    "live_results_sha256":sha(folder/"live-results.json")}
            processes = event_records(folder/"process-architecture.jsonl")
            assert processes and all(p["effective_machine"] == p["native_machine"] == machine and not p["emulated"] for p in processes)
            if suite != "TextReview":
                continue
            events = event_records(folder/"fixture-events.jsonl")
            snapshots = {x["event_id"]:x for x in events if x["kind"]=="snapshot"}
            assert len(snapshots)==len(expected)==19
            pid = read(folder/"fixture-process.json")["pid"]
            used = set()
            for name,(wanted,start,length) in expected.items():
                metrics = actual[name]["metrics"]
                event = snapshots[metrics["fixture_event_id"]]
                assert event["event_id"] not in used and event["pid"]==pid
                used.add(event["event_id"])
                state = json.loads(event["value"])
                assert state["text"] == wanted and units(wanted)==metrics["text_utf16"]
                assert state["start_utf16"]==metrics["start_utf16"] and state["length_utf16"]==metrics["length_utf16"]
                assert metrics["active_endpoint_known"] == (state["length_utf16"]==0)
                assert event["control"] == ("readonly" if name.endswith("readonly") else "edit")
                if start is not None:
                    assert state["start_utf16"]==start and state["length_utf16"]==length
                    assert state["selected"]==wanted.encode("utf-16-le")[start*2:(start+length)*2].decode("utf-16-le")
                item["independently_rechecked_snapshots"].append({"case":name,"event_id":event["event_id"],
                  "text_utf16":units(wanted),"selection_start_utf16":state["start_utf16"],
                  "selection_length_utf16":state["length_utf16"],"active_endpoint_known":metrics["active_endpoint_known"]})
            assert len(used)==len(snapshots) and not any(x["kind"]=="unexpected-change" for x in events)
        receipt["architectures"][arch] = item
    receipt["qualification_limit"] = "Native fixture text/control state, clipboard and speech log only. No actual C0 native edit receipt, active endpoint for nonempty range, IME, acoustic or complete DP-03."
    text_runs.append(receipt)

handoffs = []
for r,pin,chromium in ((47683504683,"ba43e114b434910a9fc250fd5ec1ea7eca2da1bc",False),
                        (47683522064,"89f4a507a12230fd3d75c769f85f21ca592b9151",True)):
    receipt = run(r,pin,"success")
    receipt["artifacts"] = read(evidence/str(r)/"artifacts.json")["total_count"]
    assert receipt["artifacts"]==0
    receipt["architectures"] = {}
    for j in receipt["jobs"]:
        arch = re.search(r"\((x64|arm64)\)$",j["name"])[1]
        p = evidence/str(r)/f'{j["id"]}.log'
        data = p.read_text()
        cases = re.findall(r"Z test (bounded_document_consumer_fixture::consumer_tests::[^\r\n ]+) \.\.\. ok",data)
        assert len(cases)==len(set(cases))==15
        assert "test result: ok. 15 passed; 0 failed; 0 ignored;" in data
        record={"job":j["id"],"log_sha256":sha(p),"passed_cases":sorted(cases)}
        if chromium:
            assert "test native_traversal_fixture::acknowledged::chromium_ia2_large_forward_semantic_coverage ... ok" in data
            rows = re.findall(r"DOC-P01 5000 native paragraphs: nodes=(\d+) source_bytes=(\d+) windows=(\d+) pages=(\d+) peak_observed_cache=(\d+) elapsed_us=(\d+)",data)
            assert len(rows)==1
            values = list(map(int,rows[0]))
            assert values[:5]==[10001,4800045,5000,20002,1223905]
            record["chromium_fixture"]=dict(zip(("nodes","source_bytes","windows","pages","peak_observed_cache","elapsed_us"),values))
        else:
            assert "Original owned Chromium 5000-paragraph recovery" not in data
            record["chromium_fixture"]="NOT RUN (not configured at this revision)"
        receipt["architectures"][arch]=record
    assert receipt["architectures"]["arm64"]["passed_cases"]==receipt["architectures"]["x64"]["passed_cases"]
    receipt["qualification_limit"]="Native isolated owner/serial refetch and fixture Chromium only, not actual executable integration or native product gate."
    handoffs.append(receipt)

r=47681546648
app=run(r,app_pin,"failure")
d=evidence/str(r)
p=d/"consolidated-windows-coverage/coverage.json"
coverage=read(p)
assert coverage["commit"]==app_pin and str(coverage["run_id"])==str(r) and str(coverage["run_attempt"])=="1"
assert not coverage["complete_native_acceptance"]
app["coverage_artifact"]=artifact(r,"consolidated-windows-coverage",app_pin)
app["coverage_sha256"]=sha(p)
app["suite_counts"]=dict(collections.Counter(x["status"] for x in coverage["suites"]))
app["verified_artifacts"]={}
app["failed_assertions"]=[]
app["expanded_cases"]=[]
for arch in archs:
    for name in (f"desktop-{arch}-controls",f"desktop-{arch}-applications",f"browser-{arch}-ChromeModes",f"browser-{arch}-EdgeModes"):
        m,item=manifest(d/name,app_pin,r,arch,expected_compiled="679ed81d8b0b7626f09e50152c39269cf9c25c8b")
        item["artifact"]=artifact(r,name,app_pin)
        app["verified_artifacts"][name]=item
    for suite in ("Chess","ChessHidden"):
        folder=d/f"desktop-{arch}-controls"/suite
        ev=event_records(folder/"fixture-events.jsonl")
        assert len([x for x in ev if x["kind"]=="move" and x["value"]=="2:e2e4"])==1
        assert len([x for x in ev if x["kind"]=="rewind" and x["value"]=="e2"])==1
        assert len([x for x in ev if x["kind"]=="move-notification" and x["value"]=="2:True"])==(2 if suite=="Chess" else 1)
        live={x["name"]:x for x in read(folder/"live-results.json")}
        assert live["chess-repeat-delivered"]["status"]=="passed"
        assert live["chess-repeat-announced"]["status"]=="failed" and live["chess-repeat-announced"]["metrics"]["matching_entries"]==0
    for suite in ("ChromeModes","EdgeModes"):
        folder=d/f"browser-{arch}-{suite}"/suite
        live={x["name"]:x for x in read(folder/"live-results.json")}
        assert live["web-task-link-effect"]["status"]=="failed"
        assert any("Silver link" in x.get("text","") for x in event_records(folder/"speech.jsonl"))
        assert not any("AllAloud Web CI linked meadow" in x.get("foreground",{}).get("title","") for x in event_records(folder/"foreground.jsonl"))
for s in coverage["suites"]:
    for x in s["scenarios"]:
        if x["status"]=="failed":
            app["failed_assertions"].append({"arch":s["arch"],"suite":s["suite"],"name":x["name"],"detail":x["detail"],"metrics":x.get("metrics",{})})
        if x["name"] in ("chess-rewind-effect","chess-repeat-delivered","chess-repeat-announced","web-task-link-effect","web-task-checkbox-effect","web-task-submit-effect","notepad-save-dialog-cancel","console-burst-effect","console-provenance"):
            app["expanded_cases"].append({"arch":s["arch"],"suite":s["suite"],"name":x["name"],"outcome":x["status"],"detail":x["detail"],"metrics":x.get("metrics",{})})
app["product_gate"]=False
combined=run(47685484847,third)
spec=run(47685493148,third,"success")
assert combined["conclusion"] in (None,"success","failure")
combined["native_product_matrix"]="NOT RUN; focused editing is separately recorded"
result={"third_common_ci":combined,"third_common_openspec":spec,"native_text":text_runs,"windows_handoff":handoffs,"expanded_app":app,"release_decision":"HOLD"}
(out/"w5-third-candidate-receipt.json").write_text(json.dumps(result,indent=2)+"\n")
print("Verified 4 text-architecture receipts, 176 PASS, 76 independent snapshot rechecks, 176 sealed diagnostic files; 4 handoff jobs, 60 focused tests + 2 Chromium; expanded app",app["suite_counts"],"common CI",combined["status"],combined["conclusion"])
