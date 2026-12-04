"""Independent workload summaries for synthetic hosted Windows runs."""
from collections import defaultdict
import json
from pathlib import Path
import re
import sys
from performance_report import percentile


def stats(values):
    return {"n": len(values), "p50": percentile(values, .5),
            "p95": percentile(values, .95), "p99": percentile(values, .99),
            "max": max(values, default=None)}


def rows(path):
    return json.loads(path.read_text(encoding="utf-8-sig")) if path.is_file() else []


def runtime_stages(path):
    stages = defaultdict(list)
    if not path.is_file():
        return {}
    for line in path.read_text(encoding="utf-8-sig", errors="replace").splitlines():
        for stage in ("event read", "event handled"):
            if f": {stage} " in line:
                match = re.search(r'\bus=(\d+)', line)
                if match:
                    stages[stage].append(int(match.group(1)))
        if ": runtime event dequeued " in line:
            match = re.search(r'\bqueue_wait_us=(\d+)', line)
            depth = re.search(r'\bdepth=(\d+)', line)
            if match:
                stages["runtime queue wait"].append(int(match.group(1)))
            if depth:
                stages["runtime queue depth observed"].append(int(depth.group(1)))
        if ": key " in line:
            wait = re.search(r'\bwaited_us=(\d+)', line)
            held = re.search(r'\bheld_us=(\d+)', line)
            if wait and held:
                stages["key wait plus engine"].append(int(wait.group(1)) + int(held.group(1)))
    return {k: {"unit": "items" if k == "runtime queue depth observed" else "us", **stats(v)} for k, v in stages.items()}


def summarize(root):
    large = rows(root / "LargeDocument/live-results.json")
    result = {"schema": 1, "large_document": {}, "storm": {},
              "runtime_debug_stage_timings": {},
              "limitations": ["Speech-log publication is not audible output",
                              "Fixture focus callback is not exact OS capture time",
                              "Rapid focus speech may be coalesced by design",
                              "Queue depth at dequeue is sampled, not producer high-water",
                              "Legacy stage measurements are not causal C1 traces"]}
    for label in ("start", "end"):
        group = [r for r in large if r["name"].startswith(f"large-{label}-")]
        values = [r["metrics"]["command_to_speech_log_ms"] for r in group
                  if r["status"] == "passed"
                  and r["metrics"].get("command_to_speech_log_ms") is not None
                  and r["metrics"]["command_to_speech_log_ms"] >= 0]
        result["large_document"][label] = {
            "expected": 10, "passed": sum(r["status"] == "passed" for r in group),
            "not_reached": 10 - sum(r["status"] in ("passed", "failed") for r in group),
            "unit": "ms", **stats(values)}
    for row in rows(root / "Storm/live-results.json"):
        if row["name"] in ("storm-input", "storm-delivery"):
            result["storm"][row["name"]] = {"status": row["status"], **row.get("metrics", {})}
    for suite in ("Performance", "Storm", "LargeDocument"):
        result["runtime_debug_stage_timings"][suite] = runtime_stages(root / suite / "reader-debug.txt")
    return result


if __name__ == "__main__":
    root, output = map(Path, sys.argv[1:])
    report = summarize(root)
    output.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps(report, indent=2))
