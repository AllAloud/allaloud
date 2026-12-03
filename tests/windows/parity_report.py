"""Validate replay evidence independently of the CLI exit code.

Compare individual inherited history steps without modifying corpus goldens.
Spoken-layer counts are separate; there is no per-step spoken baseline here.
"""
import hashlib
import json
from pathlib import Path
import re
import sys

STEP = re.compile(r"^\[(MATCH|DIFF |ACCEPTED)\] (\S+)  \(")
HISTORY = re.compile(r"^JAWS parity \(Ia2\): (\d+)/(\d+) steps match exactly; (\d+) accepted divergences not counted \((\d+) scenarios could not run\)$")
SPOKEN = re.compile(r"^JAWS spoken parity: (\d+)/(\d+) steps match exactly ")
BASELINE_SHA256 = 'e2d412a89f7c41568063475cd9331d9526614073233af826327da156773eb9b9'
STATES = {"MATCH": "match", "DIFF ": "mismatch", "ACCEPTED": "accepted divergence"}


def evaluate(text, baseline):
    expected = {k: v for k, v in baseline["steps"].items() if v != "spoken only"}
    actual = {}
    errors = []
    history = []
    spoken = []
    for line in text.splitlines():
        match = STEP.match(line)
        if match:
            tag, key = match.groups()
            if key in actual:
                errors.append(f"duplicate history step: {key}")
            actual[key] = STATES[tag]
        m = HISTORY.match(line)
        if m:
            history.append(tuple(map(int, m.groups())))
        m = SPOKEN.match(line)
        if m:
            spoken.append(tuple(map(int, m.groups())))
        if line.startswith("[ERROR]"):
            errors.append("replay emitted an error")
    missing = sorted(expected.keys() - actual.keys())
    added = sorted(actual.keys() - expected.keys())
    regressions = sorted(k for k in expected.keys() & actual.keys()
                         if expected[k] == "match" and actual[k] != "match")
    changed_acceptance = sorted(k for k in expected.keys() & actual.keys()
                                if (expected[k] == "accepted divergence") != (actual[k] == "accepted divergence"))
    improvements = sorted(k for k in expected.keys() & actual.keys()
                          if expected[k] == "mismatch" and actual[k] == "match")
    counts = {state: list(actual.values()).count(state) for state in STATES.values()}
    inferred = (counts["match"], counts["match"] + counts["mismatch"],
                counts["accepted divergence"], 0)
    if history != [inferred]:
        errors.append("missing, duplicate or inconsistent history summary")
    if inferred[1] != baseline["total_steps"] or inferred[2] != baseline["accepted_divergences"]:
        errors.append("history denominator or accepted divergence count changed")
    if inferred[0] < baseline["matched_steps"]:
        errors.append("history match count regressed")
    if len(spoken) != 1:
        errors.append("missing or duplicate spoken summary")
    elif spoken[0][1] != 13480 or spoken[0][0] < 12487 or spoken[0][0] > spoken[0][1]:
        errors.append("spoken-layer denominator or match floor violated")
    return {
        "name": "recorded-parity",
        "status": "failed" if errors or missing or added or regressions or changed_acceptance else "passed",
        "history": {"matched": inferred[0], "compared": inferred[1],
                    "accepted_divergences": inferred[2], "observed_steps": len(actual)},
        "spoken": {"matched": spoken[0][0], "compared": spoken[0][1]} if len(spoken) == 1 else None,
        "missing_history_steps": missing, "added_history_steps": added,
        "regressions": regressions, "improvements": improvements,
        "changed_acceptance": changed_acceptance, "errors": errors,
        "limitations": ["Recorded history and spoken comparison only; not native or acoustic proof",
                        "Spoken aggregate floor only; no per-step spoken baseline verified"]
    }


if __name__ == "__main__":
    source, baseline_path, output = map(Path, sys.argv[1:])
    baseline_bytes = baseline_path.read_bytes()
    result = evaluate(source.read_text(encoding="utf-8-sig"), json.loads(baseline_bytes))
    result["baseline_sha256"] = hashlib.sha256(baseline_bytes).hexdigest()
    if result["baseline_sha256"] != BASELINE_SHA256:
        result["errors"].append("inherited replay baseline digest changed; review required")
        result["status"] = "failed"
    output.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(result, indent=2))
    if result["status"] != "passed":
        raise SystemExit("Recorded parity gate failed")
