"""Summarize synthetic harness measurements, never audible speech timing."""
import json
import math
import sys
from pathlib import Path


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered) * fraction) - 1)] if ordered else None


def summarize(rows):
    samples = [row for row in rows if row["name"].startswith("focus-sample-") and row["status"] != "not-reached"]
    passed = [row for row in samples if row["status"] == "passed"]
    metrics = [row["metrics"] for row in passed]
    latencies = [m["command_to_speech_log_ms"] for m in metrics
                 if not m.get("runner_repair_during_action")
                 and not m.get("foreground_changed_during_observation")
                 and m.get("command_to_speech_log_ms") is not None
                 and m["command_to_speech_log_ms"] >= 0]
    interval_ms = (metrics[-1]["elapsed_ms"] - metrics[0]["elapsed_ms"]
                   if len(metrics) > 1 and all("elapsed_ms" in m for m in metrics) else 0)
    cpu_delta = metrics[-1]["cpu_seconds"] - metrics[0]["cpu_seconds"] if len(metrics) > 1 else 0
    focus_latencies = [m["fixture_focus_to_speech_log_ms"] for m in metrics
                       if not m.get("runner_repair_during_action")
                 and not m.get("foreground_changed_during_observation")
                       and m.get("fixture_focus_to_speech_log_ms") is not None
                       and m["fixture_focus_to_speech_log_ms"] >= 0]
    return {
        "schema": 1,
        "workload": "30 paced alternating native button focus transitions",
        "timing_definition": "harness invocation to first matching speech log wall-clock timestamp; includes process launch; not key capture, dispatch or audible onset",
        "expected": 30,
        "attempted": len(samples),
        "passed": len(passed),
        "failed": len(samples) - len(passed),
        "not_reached": 30 - len(samples),
        "valid_latency_samples": len(latencies),
        "samples_with_observed_foreground_change": sum(bool(m.get("foreground_changed_during_observation")) for m in metrics),
        "samples_interrupted_by_runner_repair": sum(bool(m.get("runner_repair_during_action")) for m in metrics),
        "p50_ms": percentile(latencies, .5),
        "p95_ms": percentile(latencies, .95),
        "p99_ms": percentile(latencies, .99),
        "max_ms": max(latencies, default=None),
        "clock_uncertainty": "Wall clock timestamps in separate processes, millisecond quantization; synchronization error not measured",
        "independent_fixture_focus_timing": {
            "definition": "fixture GotFocus callback epoch ms to matching speech history log; callback is not necessarily native focus capture",
            "valid_samples": len(focus_latencies),
            "p50_ms": percentile(focus_latencies, .5),
            "p95_ms": percentile(focus_latencies, .95),
            "p99_ms": percentile(focus_latencies, .99),
            "max_ms": max(focus_latencies, default=None),
        },
        "duplicate_matching_entries_observed": sum(max(0, m.get("matching_entries", 0) - 1) for m in metrics),
        "peak_sampled_working_set_bytes": max((m["working_set_bytes"] for m in metrics), default=None),
        "average_sample_interval_cpu_percent_one_core": (100000 * cpu_delta / interval_ms if interval_ms > 0 else None),
        "last_sample_cumulative_cpu_seconds": metrics[-1]["cpu_seconds"] if metrics else None,
        "startup": next((r["metrics"] for r in rows if r["name"] == "reader-startup" and r["status"] == "passed"), None),
        "limitations": ["No audio onset", "CPU is average between samples, not continuous utilization", "Fixture focus is independent; speech may be coalesced", "Storm and large document have separate suite results", "No audible interruption latency"]
    }


if __name__ == "__main__":
    source, output = map(Path, sys.argv[1:])
    report = summarize(json.loads(source.read_text(encoding="utf-8-sig")))
    output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    if report["passed"] != report["expected"] or report["valid_latency_samples"] != report["expected"]:
        raise SystemExit("Incomplete performance measurement")
