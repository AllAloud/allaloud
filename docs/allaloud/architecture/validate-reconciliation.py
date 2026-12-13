#!/usr/bin/env python3
"""Validate the specification reconciliation against pinned authored registers.
No network, runtime build, private/restricted source or native execution.
Run from any directory in the dedicated architecture worktree.
"""
from pathlib import Path
import csv
import hashlib
import io
import json
import re
import subprocess
from collections import Counter

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PINS = {
    "a1": ("b4804b88f14c97d319ff351ca42251f78989a202", "docs/allaloud/macos-roadmap/capability-reconciliation.csv", "a1_capability_id", "acceptance_id"),
    "a2_primary": ("72b2038ab81b57f0c54093f76dfdd6f0b359b356", "docs/allaloud/b2/capability-traceability.csv", "primary_id", "acceptance_ids"),
    "a2_supplementary": ("72b2038ab81b57f0c54093f76dfdd6f0b359b356", "docs/allaloud/b2/supplementary-crosswalk.csv", "supplementary_id", "acceptance_id"),
}

def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args])

def read(name):
    with (HERE / name).open(newline="", encoding="utf-8") as f:
        return list(csv.DictReader(f))

def unique(rows, field):
    result = {r[field]: r for r in rows}
    assert len(result) == len(rows), f"duplicate {field}"
    assert all(result), f"empty {field}"
    return result

def tokens(s):
    return set(filter(None, (x.strip() for x in s.split(";"))))

sources, hashes, counts, references = {}, {}, {}, {}
for group, (rev, path, id_field, acceptance_field) in PINS.items():
    data = git("show", rev + ":" + path)
    rows = list(csv.DictReader(io.StringIO(data.decode())))
    m = unique(rows, id_field)
    assert not set(m).intersection(sources), group
    sources.update({k: (group, v, acceptance_field) for k, v in m.items()})
    hashes[path] = hashlib.sha256(data).hexdigest()
    counts[group] = len(m)
    references[group] = sum(len(tokens(row[acceptance_field])) for row in rows)

assert counts == {"a1": 116, "a2_primary": 98, "a2_supplementary": 117}, counts
assert references == {"a1": 116, "a2_primary": 196, "a2_supplementary": 117}, references

cap = unique(read("capabilities.csv"), "capability_id")
cases = unique(read("acceptance-catalog.csv"), "capability_id")
cross = unique(read("source-crosswalk.csv"), "source_id")
variants = unique(read("supplementary-acceptance.csv"), "source_id")
packages = unique(read("work-packages.csv"), "package_id")
assert len(cap) == 129 and set(cap) == set(cases)
assert set(cross) == set(sources) and len(cross) == 331
assert set(variants) == {k for k, (g, _, _) in sources.items() if g == "a2_supplementary"}
assert len(variants) == 117

inverse = {k: set() for k in cap}
for sid, row in cross.items():
    group, original, field = sources[sid]
    assert tokens(row["acceptance_refs"]) == tokens(original[field]), sid
    ids = tokens(row["canonical_ids"])
    assert ids and ids <= set(cap), sid
    assert tokens(row["canonical_acceptance_ids"]) == {"AC-" + i for i in ids}, sid
    assert row["native_obligation"] and row["shared_obligation"] and row["source_risk_gate"], sid
    if "defer" in row["source_disposition"].lower():
        assert row["reactivation"], sid
    for k in ids:
        inverse[k].add(sid)

changes = ROOT / "openspec" / "changes"
active = {p.name for p in changes.iterdir() if p.is_dir() and p.name != "archive"}
# Founder-approved follow-on, separate from pinned historical crosswalk.
assert len(active) == 20 and {"establish-seamless-multilingual-speech", "evaluate-accessible-cross-platform-ui-renderer"} <= active
active_cases = 0
deferred_cases = 0
for i, row in cap.items():
    case = cases[i]
    if inverse[i]:
        assert tokens(row["source_ids"]) == inverse[i], i
    else:
        assert row["source_ids"] == "AllAloud implementation observation", i
    assert case["source_refs"] == row["source_ids"], i
    assert row["canonical_acceptance_id"] == case["test_id"] == "AC-" + i, i
    assert row["openspec_change"] == case["owner"], i
    assert row["priority"] == case["priority"], i
    assert row["disposition_rationale"] and row["baseline_state_class"], i
    for f in ("preconditions", "procedure", "expected_and_negative_assertions", "scope", "evidence_tier"):
        assert case[f].strip(), (i, f)
    if row["disposition"] == "Intentionally defer":
        deferred_cases += 1
        assert case["status"] == "DEFERRED" and "Reactivate:" in row["risks_and_reactivation"], i
    else:
        active_cases += 1
        assert case["status"] == "NOT RUN" and case["owner"] in active, i
        assert ("### " + case["test_id"] + " —") in (changes / case["owner"] / "acceptance.md").read_text(), i
assert (active_cases, deferred_cases) == (113, 16)
for sid, v in variants.items():
    assert v["variant_id"] == "C-" + sid and cross[sid]["additional_variant"] == v["variant_id"], sid
    assert tokens(v["canonical_acceptance_ids"]) == tokens(cross[sid]["canonical_acceptance_ids"]), sid
    assert v["preconditions_and_procedure"] and v["expected_and_negative_assertion"], sid

assert {r["change"] for r in packages.values() if r["change"] != "integration"} == active
visiting, done, order = set(), set(), []
def visit(i):
    assert i in packages, i
    if i in done:
        return
    assert i not in visiting, f"dependency cycle {i}"
    visiting.add(i)
    for dep in tokens(packages[i]["dependencies"]):
        visit(dep)
    visiting.remove(i)
    done.add(i)
    order.append(i)
for k in packages:
    visit(k)
edges = {(dep, k) for k, row in packages.items() for dep in tokens(row["dependencies"])}
graph = (HERE / "dependency-graph.md").read_text()
diagram = {(a.replace("_", "-"), b.replace("_", "-")) for a, b in re.findall(r"^  (\w+) --> (\w+)$", graph, re.M)}
assert diagram == edges, (diagram - edges, edges - diagram)
for ch in active:
    path = changes / ch
    for name in ("proposal.md", "design.md", "tasks.md", "acceptance.md"):
        assert (path / name).is_file(), (ch, name)
    assert list(path.glob("specs/*/spec.md")), ch
    # Integration must preserve exactly the already-checked implementation tasks.
    # The architecture-only snapshot is still checked with its original validator.
    rel = str((path / "tasks.md").relative_to(ROOT))
    def checked(text):
        return Counter(line.strip() for line in text.splitlines() if re.search(r"\[x\]", line, re.I))
    pin = "a7ca1dbacd09e5294b8de74c75a565899a1ef866"
    legacy = git("show", pin + ":" + rel).decode() if git("ls-tree", pin, "--", rel).strip() else ""
    assert checked((path / "tasks.md").read_text()) == checked(legacy), f"historical task status changed: {ch}"

# No cross-platform release gate may depend on another platform's native implementation.
def ancestors(i):
    result = set()
    for j in tokens(packages[i]["dependencies"]):
        result.add(j)
        result.update(ancestors(j))
    return result
assert "W1-MAC" not in ancestors("W5-QUALIFY-WIN")
assert "W1-WINDOWS" not in ancestors("W5-QUALIFY-MAC")
assert "W1-LINUX" not in ancestors("W5-QUALIFY-WIN") | ancestors("W5-QUALIFY-MAC")
assert "W4-BRL" not in ancestors("W5-QUALIFY-WIN") | ancestors("W5-QUALIFY-MAC")

result = {
    "source_counts": counts, "authored_acceptance_reference_counts": references,
    "authored_acceptance_references_total": sum(references.values()),
    "authored_register_sha256_raw_git_blobs": hashes,
    "canonical_capabilities": len(cap), "source_crosswalk_rows": len(cross),
    "dangling_canonical_refs": 0, "canonical_acceptance_cases": len(cases),
    "active_cases_not_run": active_cases, "deferred_cases": deferred_cases,
    "supplementary_variants": len(variants), "active_changes": len(active),
    "work_packages": len(packages), "dependency_graph_acyclic": True,
    "platform_release_independence": True,
    "dispositions": dict(Counter(r["disposition"] for r in cap.values())),
    "original_private_inventory_verification": "Not performed: authorized original transfer ZIPs not accessible; exact authored B1/B2 register IDs and acceptance references verified, not original scenario text.",
    "native_runtime_tests_run_in_architecture_assignment": 0,
}
print(json.dumps(result, indent=2))
