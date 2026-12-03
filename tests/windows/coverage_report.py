"""Aggregate isolated Windows hosted checks without converting unknowns into passes."""
from collections import Counter
import json
import os
from pathlib import Path
import sys
from qualification_evidence import validate_artifact, validate_rows

SUITES = {
    "desktop-controls": ["Desktop", "Advanced", "Notification", "Protected"],
    "desktop-applications": ["Notepad", "Explorer", "Settings"],
    "desktop-reader": ["Profiles", "OwnUi"],
    "desktop-recovery": ["Recovery", "Switch", "Crash"],
    "browser": ["Chrome", "Edge", "ChromeModes", "EdgeModes", "ChromeLandmarks", "EdgeLandmarks", "ChromeAddress", "EdgeAddress"],
    "performance": ["Performance", "Storm", "LargeDocument"],
    "framework": ["Electron", "Tauri"],
}


def expected_reports():
    for arch in ("x64", "arm64"):
        for group, suites in SUITES.items():
            for suite in suites:
                if group.startswith("desktop-"):
                    artifact = f"desktop-{arch}-{group.split('-', 1)[1]}"
                elif group in ("browser", "framework"):
                    artifact = f"{group}-{arch}-{suite}"
                else:
                    artifact = f"{group}-{arch}"
                yield arch, suite, Path(artifact) / suite / "live-results.json"
        yield arch, "Speech", Path(f"speech-{arch}/speech-results.json")
        yield arch, "Package", Path(f"package-{arch}/package-results.json")


def summarize(root, needs):
    entries = []
    strict = bool(os.environ.get('GITHUB_RUN_ID'))
    checked = {}
    plan = json.loads(Path(__file__).with_name('qualification-plan.json').read_text())
    for arch, suite, path in expected_reports():
        full = root / path
        if strict:
            artifact = path.parts[0]
            if artifact not in checked:
                checked[artifact] = validate_artifact(root / artifact, arch,
                    os.environ.get("GITHUB_SHA"), os.environ["GITHUB_RUN_ID"],
                    os.environ.get("GITHUB_RUN_ATTEMPT"))
            if checked[artifact]:
                entries.append({"arch": arch, "suite": suite, "status": "blocked",
                                "detail": checked[artifact], "scenarios": []})
                continue
        if not full.is_file():
            if suite in ("Electron", "Tauri"):
                build = full.parent.parent / f"{suite}-build/build-results.json"
                if build.is_file():
                    data = json.loads(build.read_text(encoding="utf-8-sig"))
                    if data.get("status") == "failed":
                        entries.append({"arch": arch, "suite": suite, "status": "failed",
                                        "counts": {"failed": 1}, "scenarios": [data]})
                        continue
            entries.append({"arch": arch, "suite": suite, "status": "not-reached",
                            "detail": "Expected diagnostic report absent", "scenarios": []})
            continue
        try:
            data = json.loads(full.read_text(encoding="utf-8-sig"))
            if isinstance(data, dict):
                data = [data]
            required = plan[suite] if strict else ()
            validate_rows(data, required)
        except (ValueError, OSError, TypeError) as exc:
            entries.append({"arch": arch, "suite": suite, "status": "failed",
                            "detail": str(exc), "scenarios": []})
            continue
        counts = Counter(r["status"] for r in data)
        status = ("failed" if counts["failed"] else
                  "not-reached" if counts["not-reached"] else
                  "blocked" if counts["blocked"] else
                  "unsupported" if counts["unsupported"] else
                  "not-run" if counts["not-run"] else
                  "not-tested" if counts["not-tested"] else
                  "passed" if counts["passed"] else "not-reached")
        entries.append({"arch": arch, "suite": suite, "status": status,
                        "counts": dict(counts), "scenarios": data})
    classifications = {"passed":"PASS", "failed":"FAIL", "blocked":"BLOCKED",
                       "unsupported":"UNSUPPORTED", "not-tested":"NOT RUN",
                       "not-run":"NOT RUN", "not-reached":"NOT REACHED"}
    for entry in entries:
        entry["classification"] = classifications[entry["status"]]
    return {"schema": 2, "commit": os.environ.get("GITHUB_SHA"),
            "run_id": os.environ.get("GITHUB_RUN_ID"), "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT"),
            "job_results": {k: v.get("result", "unknown") for k, v in needs.items()},
            "suites": entries}


def render(report):
    lines = ["# Windows accessibility laboratory", "",
             f"Commit: {report['commit']}; run {report['run_id']}, attempt {report['run_attempt']}", "",
             "| Suite | Architecture | Status | Passed | Failed | Blocked | Not reached | Not run | Unsupported |",
             "|---|---|---|---:|---:|---:|---:|---:|---:|"]
    for row in report["suites"]:
        c = row.get("counts", {})
        lines.append(f"| {row['suite']} | {row['arch']} | {row['classification']} | "
                     f"{c.get('passed', 0)} | {c.get('failed', 0)} | "
                     f"{c.get('blocked', 0)} | {c.get('not-reached', 0)} | {c.get('not-tested', 0)+c.get('not-run', 0)} | {c.get('unsupported', 0)} |")
    lines += ["", "Job results:"] + [f"- {k}: {v}" for k, v in report["job_results"].items()]
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    source, out = map(Path, sys.argv[1:])
    out.mkdir(parents=True, exist_ok=True)
    report = summarize(source, json.loads(os.environ.get("LAB_NEEDS", "{}")))
    (out / "coverage.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    markdown = render(report)
    (out / "coverage.md").write_text(markdown, encoding="utf-8")
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as fp:
            fp.write(markdown)
    print(markdown)
    # A real capability block remains visible in reports. Required live suites
    # cannot be missing, failed, or blocked; Speech/Package have documented optional probes.
    failures = [r for r in report["suites"]
                if r.get("detail") or r["status"] not in ("passed", "blocked", "not-tested")
                or (r["status"] in ("blocked", "not-tested") and r["suite"] not in ("Speech", "Package"))]
    if failures or any(v != "success" for v in report["job_results"].values()):
        sys.exit("Lab acceptance incomplete; see coverage.json")
