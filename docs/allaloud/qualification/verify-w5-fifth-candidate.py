"""Verify D0 fifth-candidate scoped qualification; no runtime or oracle mutation."""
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

fifth="ce3c240ea7d4f4b3494a9b78779221b465006f75"
text_pin="df26202913c3a4f4c2341fbbb419c7c70383550e"
app_pin="91bd67125d3946540934bde33307320fc6a93fa4"
host_pin="cf80cb02bd21153e67af64a746b55a7ae5766544"
ci=run(47697901736,fifth,"success")
spec=run(47697911726,fifth,"success")
assert collections.Counter(j["conclusion"] for j in ci["jobs"])=={"success":8,"skipped":1}
host=run(47695995520,host_pin,"failure")
host["observations"]=[]
assert read(evidence/"47695995520/artifacts.json")["total_count"]==0
for j in host["jobs"]:
    p=evidence/"47695995520"/f'{j["id"]}.log'
    data=p.read_text()
    observations=[
        "default render endpoint query failed: Element not found. (0x80070490)",
        "original ISpVoice::GetOutputStream failed: 0x8004503A",
        "started=false ended=false stream=1 status=Ok(()) native_result=HRESULT(0x00000000) running=0 queued=1 done=WAIT_EVENT(0) before=0 position=Ok(136536)"
    ]
    assert all(x in data for x in observations)
    assert "Native reading qualification: EventSource" in data and "Process completed with exit code 1" in data
    host["observations"].append({"job":j["id"],"log_sha256":sha(p),"observed":observations})
host["classification"]="Actual executable FAIL: native START/END absent on controlled file route despite position advance and native success status. Default render endpoint absent; physical acoustics NOT RUN. No terminal inferred."
lint=run(47696162514,text_pin,"failure")
p=evidence/"47696162514/146229516426.log"
s=p.read_text()
assert "cmp_owned" in s and "uia_text.rs:82:6" in s and "(actual.to_string() == name).then_some(element)" in s
lint["failure"]={"job":146229516426,"file":"crates/xa11y/xa11y-windows/src/uia_text.rs","line":82,"lint":"cmp_owned","log_sha256":sha(p)}
runs=[]
for r,pin in ((47696148162,text_pin),(47694349990,app_pin)):
    rec=run(r,pin,"failure")
    rec["architectures"]={}
    plan=json.loads(git("show",pin+":tests/windows/qualification-plan.json"))
    for arch,machine in archs.items():
        name=("app-effects-" if r==47694349990 else "text-review-")+arch
        d=evidence/str(r)/name
        m,item=manifest(d,pin,r,arch)
        item["artifact"]=artifact(r,name,pin)
        item["suites"]={}
        assert len(m["files"])==(64 if r==47694349990 else 46)
        for p in sorted(d.glob("*/live-results.json")):
            suite=p.parent.name
            rows=read(p)
            if suite=="TypedTextNative":
                assert rows["name"]=="typed-native-setup" and rows["status"]=="failed"
                assert rows["before"] is None and rows["after"] is None
                assert "System.Object[]" in rows["detail"] and "System.Uri" in rows["detail"]
                item["suites"][suite]={"setup":rows,"actual_C0_effects":"NOT RUN","log_sha256":sha(p)}
                continue
            entries=[x for x in rows if x["status"]!="info"]
            actual={x["name"]:x for x in entries}
            assert len(actual)==len(entries) and set(actual)==set(plan[suite])
            item["suites"][suite]={"counts":dict(collections.Counter(x["status"] for x in entries)),
                "results":[{"name":x["name"],"status":x["status"],"detail":x["detail"],"metrics":x.get("metrics",{})} for x in entries]}
            if suite=="TextReview":
                events=event_records(p.parent/"fixture-events.jsonl")
                snaps={x["event_id"]:x for x in events if x["kind"]=="snapshot"}
                pid=read(p.parent/"fixture-process.json")["pid"]
                used=set()
                for case,(wanted,start,length) in expected.items():
                    assert actual[case]["status"]=="passed"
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
                assert len(used)==len(snaps)==19
                item["snapshots_rechecked"]=len(used)
            if suite in ("Chess","ChessHidden"):
                ev=event_records(p.parent/"fixture-events.jsonl")
                assert len([x for x in ev if x["kind"]=="move" and x["value"]=="2:e2e4"])==1
                assert actual["chess-repeat-delivered"]["status"]=="passed"
                assert actual["chess-repeat-announced"]["status"]=="failed" and actual["chess-repeat-announced"]["metrics"]["matching_entries"]==0
                trace=(p.parent/"reader-debug.txt").read_text()
                callbacks=trace.count("UIA notification chars=")
                publications=trace.count('okur_windows::events::windows: event kind="application notification"')
                assert callbacks==(4 if suite=="Chess" else 2) and publications==1
                item["suites"][suite]["callback_logs"]=callbacks
                item["suites"][suite]["publication_logs"]=publications
            if r==47694349990 and suite in ("ChromeModes","EdgeModes"):
                link=actual["web-task-link-effect"]
                assert link["status"]=="failed" and link["metrics"]["stage"]=="action-effect"
                fore=link["metrics"]
                for k in ("pid","handle","process","session"):
                    assert fore["original_foreground"][k]==fore["action_foreground"][k]==fore["foreground"][k]
                assert actual["web-task-checkbox-effect"]["status"]==actual["web-task-submit-effect"]["status"]=="passed"
                assert any("Silver link" in x.get("text","") for x in event_records(p.parent/"speech.jsonl"))
        rec["architectures"][arch]=item
    runs.append(rec)
maclog=git("show","99083a35:tests/macos/qualification-preview4-controlled-7e4777f0.txt")
assert b"33 passed; 0 failed" in maclog and b"2 passed; 0 failed" in maclog
assert b"modeled_gesture_is_exactly_one_actual_reducer_commit" in maclog and b"has overflowed its stack" in maclog and b"QUALIFICATION_EXIT=101" in maclog
assert b"No Apple SDK compile or native execution" in maclog
witness=git("show","47fc7583:crates/okur-macos/src/integrated_fixture_document.rs")
assert b"pub fn observe_modeled_input" in witness and b"Err(ErrorCode::Unsupported)" in witness
mac={"candidate":"7e4777f0af67766ddea7760273eb646069d2f42b","receipt":"99083a35a156a548345ebc7614e544af89d19b9c","log_sha256":digest(maclog),"portable_helpers":33,"host_placement":2,"unoptimized_modeled_gesture":"FAIL stack overflow exit 101","executable_source":"47fc7583e730433cb65de31fd84865e1edb5f374","modeled_input":"Source refusal Unsupported; native not executed","native_mac":"NOT RUN"}
L=root.parent/"allaloud-linux-native-migration/target/qualification-evidence"
linux={"source":"6ce0977213df70fd0b3fe5bd8cbf2aa31efd21dd","binary_sha256":sha(L/"selected-ssip-wire-v4"),"logs":{}}
assert linux["binary_sha256"]=="3a5560d140bd60e11b188402743f14ea1d938543bb6e00a64eaaf6800401ac8f"
for name,n,needles in (
    ("unit",4,["exact_terminal_waits_for_original_cancel_reply"]),
    ("native",1,["post-cancel quiet samples=8028","cancel/replacement terminal and command drain"]),
    ("foreign",1,["message: 2, client: 2","message: 1, client: 1","post-cancel quiet samples=8011"]),
):
    p=L/f"selected-ssip-wire-v4-{name}.log"
    s=p.read_text()
    assert f"test result: ok. {n} passed; 0 failed;" in s and all(x in s for x in needles)
    linux["logs"][name]={"sha256":sha(p),"passed":n,"observations":needles}
linux["scope"]="Scoped private SSIP exact original client cancellation, independent other client survives; quiet foreign PCM after completion, not silence during foreign speech. Not integrated W2 or physical output."
pending=[run(r,"8783b071d6652aacf27f72cb57a988f6a613bad9") for r in (47700948507,47700946741,47700945796)]
successors=[
    run(47701051383,"8de611840fbd54922145f63e94c24be6856d5860"),
    run(47701074529,"8de611840fbd54922145f63e94c24be6856d5860"),
    run(47701014309,"f22616a8087206d78f7f5ecb731bb812d9c3f964"),
    run(47701013986,"19e36d980fdb21a4cea644b49baea8d593635b57"),
    run(47701010936,"19e36d980fdb21a4cea644b49baea8d593635b57"),
    run(47701035558,"ba19d7b5babfb1e57622b6d9be63fa39f66ebf92"),
]
result={"successors_observed":successors,"fifth_ci":ci,"fifth_openspec":spec,"windows_executable_failure":host,"typed_text_lint_failure":lint,"native_artifacts":runs,"mac_local":mac,"linux_local":linux,"text_successor_observed":pending,"release_decision":"HOLD"}
(out/"w5-fifth-candidate-receipt.json").write_text(json.dumps(result,indent=2)+"\n")
print("Verified",sum(x["verified_files"] for r in runs for x in r["architectures"].values()),"diagnostic hashes,",sum(x["snapshots_rechecked"] for r in runs for x in r["architectures"].values()),"native snapshots, 2 failed executable jobs, 4+2 Linux tests; fifth CI 8 PASS")
