"""Independent follow-up receipt; run at W5 repository root with retained run evidence."""
import collections
import hashlib
import json
import struct
import tarfile
from pathlib import Path

root = Path.cwd()
evidence = root.parent / "allaloud-preview-qualification-evidence"
out = root / "docs/allaloud/qualification"

def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def metadata(run, expected):
    path = evidence / str(run) / "run-metadata.json"
    data = json.loads(path.read_text())
    assert data["headSha"] == expected and data["status"] == "completed"
    return {
        "run": run, "sha": expected, "conclusion": data["conclusion"],
        "metadata_sha256": sha256(path),
        "jobs": [{"id": j["databaseId"], "name": j["name"],
                  "conclusion": j["conclusion"]} for j in data["jobs"]],
    }

common_sha = "f5276bf28ad80840affb066307a08740cc39c0a4"
common = metadata(47678222935, common_sha)
spec = metadata(47678231448, common_sha)
assert common["conclusion"] == spec["conclusion"] == "success"
assert collections.Counter(j["conclusion"] for j in common["jobs"]) == {"success": 8, "skipped": 1}
assert [j["name"] for j in common["jobs"] if j["conclusion"] == "skipped"] == ["Controlled synthetic ingress soak"]
common["native_product_matrix"] = "NOT RUN"
win_sha = "eae5297760733a5444ea2d711b590ece11575531"
win_ci = metadata(47678266382, win_sha)
win = metadata(47678269869, win_sha)
assert win_ci["conclusion"] == "success" and win["conclusion"] == "failure"
wd = evidence / "47678269869"
p = wd / "consolidated-windows-coverage/coverage.json"
coverage = json.loads(p.read_text())
assert coverage["commit"] == win_sha and str(coverage["run_id"]) == "47678269869"
assert str(coverage["run_attempt"]) == "1" and not coverage["complete_native_acceptance"]
win["suite_counts"] = dict(collections.Counter(s["status"] for s in coverage["suites"]))
win["failed_assertions"] = [
    {"arch": s["arch"], "suite": s["suite"], "name": x["name"], "detail": x["detail"]}
    for s in coverage["suites"] for x in s["scenarios"] if x["status"] == "failed"
]
win["coverage_sha256"] = sha256(p)
win["retained_refetch_tests"] = {}
for arch, job in (("arm64", 146173050948), ("x64", 146173051027)):
    assert any(j["id"] == job and j["conclusion"] == "success" for j in win["jobs"])
    p = wd / f"{job}-retained-tests.txt"
    lines = sorted(p.read_text().splitlines())
    assert len(lines) == len(set(lines)) == 8
    assert all(x.startswith("test bounded_document_consumer_fixture::consumer_tests::retained_refetch_tests::") and x.endswith(" ... ok") for x in lines)
    win["retained_refetch_tests"][arch] = {
        "job": job, "test_names": [x.split("::")[-1].removesuffix(" ... ok") for x in lines],
        "filtered_log_sha256": sha256(p)
    }
assert win["retained_refetch_tests"]["arm64"]["test_names"] == win["retained_refetch_tests"]["x64"]["test_names"]
win["product_gate"] = False

mac_sha = "df2e6f5b83a7e90f4fb64c40fffe46d7d819a6c5"
mac = metadata(47592825654, mac_sha)
assert mac["conclusion"] == "success"
md = evidence / "47592825654/allaloud-macos-diagnostics"
build = (md / "build-environment.txt").read_text()
assert build.splitlines()[0] == mac_sha and "aarch64-apple-darwin" in build
status = json.loads((md / "native-evidence-status.json").read_text())
assert collections.Counter(status.values()) == {"PASS": 18, "NOT RUN": 1}
mac["fixture_status"] = status
mac["diagnostic_sha256"] = {p.name: sha256(p) for p in sorted(md.iterdir()) if p.is_file()}
mac["environment"] = build
def jsonl(name):
    return [json.loads(line) for line in (md / name).read_text().splitlines() if line.strip()]
wide = jsonl("macos-document-structure-full.jsonl")
for x in wide:
    if x["event"] == "doc_p01_wide_structure":
        assert x["extent"] == x["samples"] and x["full_coverage"] and x["identity_order_verified"] and x["parent_verified"]
assert [x["extent"] for x in wide if x["event"] == "doc_p01_wide_structure"] == [10000, 25000, 100001]
assert wide[-1]["revision_pinned"] is False and wide[-1]["depth_edges"] == 160
mac["wide_tree"] = wide
mac["range"] = jsonl("macos-document-ranges.jsonl")
mac["speech"] = jsonl("macos-rust-speech.jsonl")
mac["speech_controls"] = jsonl("macos-rust-controls.jsonl")
assert mac["speech"][-1]["audible_verified"] is False and mac["speech_controls"][-1]["audible_verified"] is False
mac["recovery"] = jsonl("macos-recovery.jsonl")
mac["typed_focus"] = jsonl("macos-typed-focus.jsonl")
archive = evidence / "47592825654/allaloud-experimental-macos-arm64/allaloud-macos-arm64.tar.gz"
mac["archive"] = {"artifact_id": 15963613122, "sha256": sha256(archive), "members": {}}
with tarfile.open(archive, "r:gz") as tar:
    members = tar.getmembers()
    assert len({m.name for m in members}) == len(members)
    for m in members:
        if m.isfile():
            data = tar.extractfile(m).read()
            assert len(data) == m.size
            mac["archive"]["members"][m.name] = hashlib.sha256(data).hexdigest()
    info = tar.extractfile("allaloud-macos-arm64/BUILD-INFO.txt").read().decode()
    assert info.splitlines()[0] == mac_sha and "arm64" in info
    mac["archive"]["build_info"] = info
    for n in ("allaloud", "macos-lab", "AllAloudPilot.app/Contents/MacOS/allaloud",
              "AllAloudValidation.app/Contents/MacOS/AllAloudValidation"):
        data = tar.extractfile("allaloud-macos-arm64/" + n).read(12)
        magic, cpu, subtype = struct.unpack("<III", data)
        assert magic == 0xfeedfacf and cpu == 0x0100000c, (n, hex(magic), hex(cpu))
mac["archive"]["verified_arm64_macho_members"] = 4
mac["archive"]["signature_verified"] = False
mac["product_gate"] = False

linux = []
for run, pin, job in (
    (47622548798, "6a079692b7b75b706c4cfee070fb105f7f637515", 145996656591),
    (47622828356, "d21168913192c73e539c9c4e73fb4e5e011cd71d", 146000117874),
):
    receipt = metadata(run, pin)
    assert any(j["id"] == job and j["conclusion"] == "success" for j in receipt["jobs"])
    receipt["native_fixture_job"] = job
    receipt["evidence_limit"] = "Hosted job/step result verified; detailed scenario logs unavailable from current retrieval. No general provider authority, integrated host, physical, or allocation pass."
    linux.append(receipt)

result = {"second_common": common, "second_common_openspec": spec, "windows_ci": win_ci,
          "windows_isolated": win, "macos_isolated": mac, "linux_isolated": linux,
          "release_decision": "HOLD"}
(out / "w5-successor-native-receipt.json").write_text(json.dumps(result, indent=2) + "\n")
print("Verified:", common["conclusion"], win["suite_counts"], "macOS", len(status),
      "Mach-O", mac["archive"]["verified_arm64_macho_members"], "Linux jobs", len(linux))
