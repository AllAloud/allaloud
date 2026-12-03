"""Aggregate isolated Windows hosted checks without converting unknowns into passes."""
from collections import Counter
import json
import hashlib
import os
from pathlib import Path
import sys
from independent_oracles import verify_effects
from parity_report import BASELINE_SHA256, evaluate as evaluate_parity
from qualification_evidence import (validate_artifact, validate_rows, read_native_manifest,
                                    validate_live_environment, strict_json)

REQUIRED_JOBS = {"build", "tests", "replay", "desktop", "browser", "speech", "performance", "package", "framework", "harness"}

SUITES = {
    "desktop-controls": ["Desktop", "Advanced", "Notification", "Protected", "Chess", "ChessHidden", "Keyboard"],
    "desktop-applications": ["Notepad", "Explorer", "Settings", "Console"],
    "desktop-reader": ["Profiles", "OwnUi"],
    "desktop-recovery": ["Recovery", "Switch", "Crash", "Emergency"],
    "browser": ["Chrome", "Edge", "ChromeModes", "EdgeModes", "ChromeLandmarks", "EdgeLandmarks", "ChromeAddress", "EdgeAddress", "FirefoxProviders"],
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
        yield arch, "Parity", Path(f"parity-{arch}/parity-results.json")
        yield arch, "Speech", Path(f"speech-{arch}/speech-results.json")
        yield arch, "Package", Path(f"package-{arch}/package-results.json")


def summarize(root, needs, *, strict=False):
    entries = []
    checked = {}
    manifests = {}
    plan = json.loads(Path(__file__).with_name('qualification-plan.json').read_text())
    for arch, suite, path in expected_reports():
        full = root / path
        if strict:
            artifact = path.parts[0]
            if artifact not in checked:
                checked[artifact] = validate_artifact(root / artifact, arch,
                    os.environ.get("GITHUB_SHA"), os.environ.get("GITHUB_RUN_ID"),
                    os.environ.get("GITHUB_RUN_ATTEMPT"))
            if not checked[artifact] and artifact not in manifests:
                manifests[artifact] = read_native_manifest(root / artifact)
            if checked[artifact]:
                entries.append({"arch": arch, "suite": suite, "status": "blocked",
                                "detail": checked[artifact], "scenarios": []})
                continue
        if not full.is_file():
            if suite in ("Electron", "Tauri"):
                build = full.parent.parent / f"{suite}-build/build-results.json"
                if build.is_file():
                    try:
                        data = strict_json(build.read_text(encoding="utf-8-sig"))
                        if not isinstance(data, dict) or data.get("status") not in ("passed","failed"):
                            raise ValueError("invalid framework build result")
                    except (ValueError, OSError, TypeError) as exc:
                        entries.append({"arch": arch, "suite": suite, "status": "blocked",
                                        "detail": f"Invalid framework build evidence: {exc}", "scenarios": []})
                        continue
                    if data.get("status") == "failed":
                        entries.append({"arch": arch, "suite": suite, "status": "failed",
                                        "counts": {"failed": 1}, "scenarios": [data]})
                        continue
            entries.append({"arch": arch, "suite": suite, "status": "not-reached",
                            "detail": "Expected diagnostic report absent", "scenarios": []})
            continue
        try:
            data = strict_json(full.read_text(encoding="utf-8-sig"))
            if suite == "Parity" and isinstance(data, dict):
                data = [data]
            required = plan[suite] if strict else ()
            validate_rows(data, required)
            if strict and suite == "Parity":
                baseline_path = Path(__file__).resolve().parents[2] / "corpus/parity-baseline.json"
                baseline_bytes = baseline_path.read_bytes()
                digest = hashlib.sha256(baseline_bytes).hexdigest()
                expected = evaluate_parity((full.parent / "parity.txt").read_text(encoding="utf-8-sig"),
                                           json.loads(baseline_bytes))
                expected["baseline_sha256"] = digest
                if digest != BASELINE_SHA256:
                    expected["errors"].append("inherited replay baseline digest changed; review required")
                    expected["status"] = "failed"
                if data != [expected]:
                    raise ValueError("recorded parity report does not agree with sealed step inventory")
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
        entry = {"arch": arch, "suite": suite, "status": status,
                 "counts": dict(counts), "scenarios": data}
        if strict:
            entry["artifact"] = path.parts[0]
            manifest = manifests[path.parts[0]]
            entry["build"] = {k: manifest[k] for k in ("commit", "compiled_commit", "build_inputs",
                             "executable_hashes", "machine", "compiler", "os_build", "shell_architecture")}
            oracle_errors = verify_effects(full.parent, suite, data)
            if oracle_errors:
                entry["observed_status"] = status
                entry["status"] = "failed"
                entry["detail"] = "; ".join(oracle_errors)
            if not oracle_errors and suite not in ("Speech", "Package", "Parity") and (status == "passed" or
                    (suite == "Console" and status == "not-run")):
                blocker = validate_live_environment(full.parent, arch)
                if blocker:
                    entry["status"], entry["detail"] = "blocked", blocker
        entries.append(entry)
    if strict:
        for arch in ("x64", "arm64"):
            identities = {json.dumps({k: m[k] for k in ("compiled_commit", "build_inputs",
                                       "executable_hashes", "compiler")}, sort_keys=True)
                          for m in manifests.values() if m["architecture"] == arch}
            if len(identities) > 1:
                for entry in entries:
                    if entry["arch"] == arch:
                        entry["observed_status"] = entry["status"]
                        # Preserve an observed failure, while invalidating all acceptance.
                        if entry["status"] != "failed":
                            entry["status"] = "blocked"
                        entry["detail"] = "Mixed native executable identities within one architecture/attempt"
    layers = {
        "recorded-parity":"recorded-replay",
        "reader-startup":"reader-readiness", "graceful-stop":"process-exit",
        "onecore-voice-query":"backend-inventory", "sapi-voice-query":"backend-inventory",
        "sapi-file-render":"pcm-file-render", "selected-sapi-voice-render":"pcm-file-render",
        "sapi-queued-purge":"synthesizer-queue", "default-audio-endpoint":"endpoint-availability",
        "active-audible-interruption":"acoustic-required",
        "chess-board-navigation":"application-effect","chess-piece-selection":"application-effect",
        "chess-move-delivered":"application-effect","chess-notification-sources":"provider-call-result",
        "chess-move-announcement":"speech-history","chess-pane-navigation":"application-effect",
        "emergency-external-stop":"process-exit","emergency-keyboard-restored":"application-effect",
        "protected-ordinary-before":"application-effect","protected-focus":"application-effect",
        "protected-input-delivered":"application-effect","protected-speech-redaction":"speech-history-privacy",
        "protected-ordinary-after":"application-effect","protected-diagnostic-redaction":"diagnostic-privacy",
        "console-input-delivered":"application-effect","console-independent-output":"application-effect",
        "console-provenance":"causal-provenance-required",
        "keyboard-uia-focus":"uia-provider-observation","keyboard-msaa-focus":"msaa-provider-observation",
        "keyboard-reader-title-command":"speech-history","keyboard-reader-command-no-edit":"application-effect",
        "firefox-uia-focus":"uia-provider-observation","firefox-ia2-interface":"ia2-interface-availability",
        "firefox-dom-input":"application-effect","firefox-ia2-document":"ia2-document-required",
        "notification-first-count":"speech-history","notification-independent-repeat":"provider-call-result",
        "notification-repeat-announced":"speech-history",
    }
    classifications = {"passed":"PASS", "failed":"FAIL", "blocked":"BLOCKED",
                       "unsupported":"UNSUPPORTED", "not-tested":"NOT RUN",
                       "not-run":"NOT RUN", "not-reached":"NOT REACHED"}
    for entry in entries:
        entry["classification"] = classifications[entry["status"]]
        for row in entry["scenarios"]:
            if row.get("status") in classifications:
                row["classification"] = classifications[row["status"]]
                name = row.get("name", "")
                row["evidence_layer"] = layers.get(name,
                    "application-effect-and-uia" if name in ("address-settled","address-rapid","address-repeat") else
                    "speech-history-and-native-document-focus" if name.startswith("address-return-") else
                    "application-effect" if name.startswith("keyboard-") and name not in ("keyboard-fixture-ready",) else
                    "legacy-scenario-specific")
        optional = {"Speech":{"default-audio-endpoint","active-audible-interruption"},
                    "Package":{"unc"},
                    "Console":{"console-provenance"}}.get(entry["suite"], set())
        entry["required_gate"] = (entry["status"] == "passed" or
            (entry["status"] in ("blocked","not-tested","not-run") and not entry.get("detail")
             and bool(entry["scenarios"])
             and all(r.get("status") in ("passed","info") or
                     (r.get("name") in optional and r.get("status") in ("blocked","not-tested","not-run"))
                     for r in entry["scenarios"])))
    return {"schema": 2, "provenance_required": strict, "commit": os.environ.get("GITHUB_SHA"),
            "run_id": os.environ.get("GITHUB_RUN_ID"), "run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT"),
            "configured_suites_complete": strict and set(needs) == REQUIRED_JOBS and all(v.get("result") == "success" for v in needs.values()) and all(r["status"] == "passed" for r in entries),
            "complete_native_acceptance": False,
            "acceptance_limitations": ["Hosted suite matrix is not the full canonical native catalog", "Physical audio and human acceptance require separate evidence"],
            "job_results": {k: v.get("result", "unknown") for k, v in needs.items()},
            "missing_job_results": sorted(REQUIRED_JOBS - set(needs)) if strict else [],
            "suites": entries, "deferred_suites": [{"suite": "Console causal provenance", "classification": "NOT RUN", "detail": "Requires C1 provenance instrumentation"}, {"suite": "Firefox IA2 document navigation", "classification": "NOT RUN", "detail": "Current direct IA2 snapshot implementation is Chromium-specific; no Firefox substitution"}, {"suite": "Java access bridge", "classification": "NOT RUN", "detail": "Dedicated JVM/access bridge fixture not provisioned"}]}


def render(report):
    lines = ["# Windows accessibility laboratory", "",
             f"Commit: {report['commit']}; run {report['run_id']}, attempt {report['run_attempt']}", "",
             f"Configured hosted suites complete: {report['configured_suites_complete']}", "",
             "Full native qualification requires separate canonical and physical evidence.", "",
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
    report = summarize(source, json.loads(os.environ.get("LAB_NEEDS", "{}")),
                       strict=bool(os.environ.get("GITHUB_RUN_ID")))
    (out / "coverage.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    markdown = render(report)
    (out / "coverage.md").write_text(markdown, encoding="utf-8")
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as fp:
            fp.write(markdown)
    print(markdown)
    # A real capability block remains visible in reports. Required live suites
    # cannot be missing, failed, or blocked; Speech/Package have documented optional probes.
    failures = [r for r in report["suites"] if not r["required_gate"]]
    if not report["provenance_required"] or report["missing_job_results"] or failures or any(v != "success" for v in report["job_results"].values()):
        sys.exit("Lab acceptance incomplete; see coverage.json")
