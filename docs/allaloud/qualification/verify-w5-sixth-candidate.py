"""Verify D0 sixth-candidate scoped qualification; no runtime or oracle mutation."""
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
sixth="1c65c13a81dd530ca816d6e35138496d31877893"
ci=run(47704822784,sixth,"success")
spec=run(47704832940,sixth,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
components=[]
for r,pin in ((47702037762,"edd23a17f1b1cd7e0d18c36f4dc635c89e304ad4"),(47702041386,"edd23a17f1b1cd7e0d18c36f4dc635c89e304ad4"),(47701010936,"19e36d980fdb21a4cea644b49baea8d593635b57"),(47701035558,"ba19d7b5babfb1e57622b6d9be63fa39f66ebf92"),(47702996014,"94670c87d0da75c766f7f2af4a10e42d3f477ad8")):
    components.append(run(r,pin,"success"))
for pin in ("19e36d98","edd23a17","ba19d7b5"):
    subprocess.run(["git","merge-base","--is-ancestor",pin,sixth],check=True)
paths=["crates/okur-runtime/src/speech/output_port/document_window/plain_reading.rs","crates/okur-runtime/src/speech/output_port/document_window/plain_reading/tests.rs"]
assert not git("diff","edd23a17",sixth,"--",*paths)
component_scope={"owned_continuation":"exact hosted component CI green; source unchanged in sixth; actual host service_plain attachment not present at sixth","source_test_names":re.findall(r"^fn (closed_plain_line_\w+)\(",git("show",sixth+":"+paths[1]).decode(),re.M),"individual_hosted_logs":"Filtered job log retrieval returned no lines; no independent individual test-count credit."}
assert len(component_scope["source_test_names"])==4
assert b"service_plain" not in git("show",sixth+":crates/okur-runtime/src/host.rs")
host=run(47701014309,"f22616a8087206d78f7f5ecb731bb812d9c3f964","failure")
host["logs"]=[]
for j in host["jobs"]:
    p=evidence/"47701014309"/f'{j["id"]}.log'
    s=p.read_text()
    needles=["default render endpoint query failed: Element not found. (0x80070490)","original ISpVoice::GetOutputStream failed: 0x8004503A","notify=0x240000006 queued=0x240000006 count=0","started=false ended=false stream=1","before=0 position=Ok(136536) notify_signals=0 maximum_queued=0"]
    assert all(n in s for n in needles)
    assert "Native reading qualification: EventSource" in s
    host["logs"].append({"job":j["id"],"sha256":sha(p),"observations":needles})
host["classification"]="Executable FAIL; actual registered mask, zero queued events/signals, no START/END. Default endpoint absent, acoustic NOT RUN. PCM and done not terminal."
runs=[]
for r,pin,prefix,outcome,count in (
 (47701051383,"8de611840fbd54922145f63e94c24be6856d5860","app-effects-","success",22),
 (47700960224,"f2ba87472f964c5a4d72f6c4e2ba83e2f20cabeb","app-effects-","success",22),
 (47701172947,"08d7ad9314b62dc0b3a48f2af0220475fcb4b7fb","notification-receipts-","failure",None),
 (47702996489,"94670c87d0da75c766f7f2af4a10e42d3f477ad8","text-review-","failure",55),
):
    rec=run(r,pin,outcome)
    plan=json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    rec["architectures"]={}
    for arch in archs:
        name=prefix+arch
        d=evidence/str(r)/name
        m,item=manifest(d,pin,r,arch)
        item["artifact"]=artifact(r,name,pin)
        assert len(m["files"])==(count if count is not None else (43 if arch=="x64" else 44))
        item["suites"]={}
        for p in sorted(d.glob("*/live-results.json")):
            suite=p.parent.name
            entries=[x for x in read(p) if x["status"]!="info"]
            actual={x["name"]:x for x in entries}
            assert len(actual)==len(entries) and set(actual)==set(plan[suite]),(r,arch,suite)
            item["suites"][suite]={"counts":dict(collections.Counter(x["status"] for x in entries)),"results":entries}
            if outcome=="success":
                assert suite in ("ChromeModes","EdgeModes") and len(entries)==9
                assert all(x["status"]=="passed" for x in entries)
                for key,effect in (("link","linked meadow"),("checkbox","checked true"),("submit","submitted q true")):
                    assert actual[f"web-task-{key}-effect"]["detail"]=="Independent DOM effect: "+effect
            if suite in ("Chess","ChessHidden","Notification"):
                trace=(p.parent/"reader-debug.txt").read_text()
                receipts=re.findall(r"native notification receipt compatibility=Some\((\w+)\).*?ordinal=(\d+)",trace)
                item["suites"][suite]["compatibility_receipts"]=[{"ordinal":int(o),"decision":v} for v,o in receipts]
                if suite in ("Chess","ChessHidden"):
                    n=4 if suite=="Chess" else 2
                    assert receipts==[("Publish","1")]+[("EqualTextWithinCompatibilityWindow",str(i)) for i in range(2,n+1)]
                    assert actual["chess-repeat-delivered"]["status"]=="passed"
                    assert actual["chess-repeat-announced"]["status"]=="failed" and actual["chess-repeat-announced"]["metrics"]["matching_entries"]==0
                    ev=event_records(p.parent/"fixture-events.jsonl")
                    assert len([x for x in ev if x["kind"]=="move" and x["value"]=="2:e2e4"])==1
                elif arch=="x64":
                    assert receipts==[("Publish","1"),("EqualTextWithinCompatibilityWindow","2")]
                    assert actual["notification-repeat-announced"]["status"]=="failed"
                else:
                    assert not receipts and actual["uia-notification"]["status"]=="failed"
                    assert actual["notification-repeat-announced"]["status"]=="not-reached"
            if suite=="TextReview":
                events=event_records(p.parent/"fixture-events.jsonl")
                snaps={x["event_id"]:x for x in events if x["kind"]=="snapshot"}
                pid=read(p.parent/"fixture-process.json")["pid"]
                used=set()
                for case,(wanted,start,length) in expected.items():
                    x=actual[case]
                    assert x["status"]=="passed"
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
                assert all(actual[n]["status"]=="passed" for n in ("text-review-copy-feedback","text-review-cut-feedback"))
            if suite=="TypedTextNative":
                assert actual["typed-native-ready"]["status"]==actual["typed-native-unknown"]["status"]=="passed"
                for case,msg in (("select","native active-caret pattern unavailable"),("replace","native active-caret pattern unavailable"),("active","native composition observed Idle, expected Active"),("unknown","original native text receipt and owner drain verified")):
                    x=actual["typed-native-"+case]
                    assert x["before"]==x["after"]
                    assert msg in (p.parent/(case+(".stdout.txt" if case=="unknown" else ".stderr.txt"))).read_text()
                    assert x["status"]==("passed" if case=="unknown" else "failed")
                assert actual["typed-native-unknown"]["before"]["composing"] and actual["typed-native-active"]["before"]["composing"]
        rec["architectures"][arch]=item
    runs.append(rec)
maclog=git("show","df2adf90:tests/macos/qualification-unoptimized-gesture-ba19d7b5.txt")
assert b"RUST_MIN_STACK=\n" in maclog and b"unoptimized" in maclog and b"modeled_gesture_is_exactly_one_actual_reducer_commit ... ok" in maclog and b"QUALIFICATION_EXIT=0" in maclog
mac={"receipt":"93a22c85cbd33472b7fd17595f5fae4b80c06799","stack_test_source":"ba19d7b5babfb1e57622b6d9be63fa39f66ebf92","log_sha256":digest(maclog),"unoptimized_test":"PASS 1/1; no stack increase","platform_candidate":"40d580fd46841b12e7c32654cca754326cfbd1be","native_mac":"NOT RUN; modeled input and selected AVSpeech health unresolved"}
L=root.parent/"allaloud-linux-native-migration/target/qualification-evidence"
linux={"source":"defac239a426428c8076fc25abe8e23a833ef5a8","hashes":{}}
known={"preview5-ssip-wire-v2":"0e3d90a44f49cd4259878d0f2d8e49088a46bf93d7e2b85d2ed0bda42845912a","preview5-ssip-wire-v2-native.log":"ad03e3286c96c0cbe09ee39cd125d21f933aba29fd12c84f33557e064188cec4","preview5-ssip-wire-v2-foreign.log":"756f959679a92b6b6cea2c284ad5574ab1ac350260f3e9cad308f74c54133ca4","preview5-ssip-wire-v2-unit.log":"f48ca006f34b92fa89e09d794483ec9a63ee5b096253ea2ebe7bcc34b4656435"}
for name,h in known.items():
    assert sha(L/name)==h
    linux["hashes"][name]=h
for name,n,quiet in (("native",1,8028),("foreign",1,8022)):
    s=(L/f"preview5-ssip-wire-v2-{name}.log").read_text()
    assert f"test result: ok. {n} passed; 0 failed;" in s
    assert "socket inode retained across cancellation, absent after final tagged drain" in s
    assert f"post-cancel quiet samples={quiet}" in s
assert "4 passed; 0 failed;" in (L/"preview5-ssip-wire-v2-unit.log").read_text()
linux["scope"]="4 unit + 2 native private wire tests; independent descriptor absent after final terminal while process remains alive. Not proof daemon backing drain, integrated W2, native input authority or physical speech."
result={"sixth_ci":ci,"sixth_openspec":spec,"components":components,"component_scope":component_scope,"native_runs":runs,"windows_executable_failure":host,"mac_local":mac,"linux_local":linux,"release_decision":"HOLD"}
(out/"w5-sixth-candidate-receipt.json").write_text(json.dumps(result,indent=2)+"\n")
print("Verified",sum(x["verified_files"] for r in runs for x in r["architectures"].values()),"sealed files; 72 browser assertions, 38 native snapshots, exact notification predicate and typed failures, sixth CI 8 PASS")
