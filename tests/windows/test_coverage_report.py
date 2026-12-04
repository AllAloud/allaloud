import json
import os
from unittest.mock import patch
import tempfile
import unittest
from pathlib import Path
from coverage_report import summarize, expected_reports


class CoverageReportTests(unittest.TestCase):
    def test_missing_is_not_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = summarize(Path(tmp), {"build": {"result": "failure"}})
            self.assertEqual(result["job_results"]["build"], "failure")
            self.assertTrue(all(s["status"] == "not-reached" for s in result["suites"]))

    def test_mixed_scenario_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, _, rel = next(expected_reports())
            path = root / rel
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps([{"name": "a", "status": "passed"},
                                       {"name": "b", "status": "failed"}]))
            self.assertEqual(summarize(root, {})["suites"][0]["status"], "failed")


    def test_framework_build_failure_is_reported(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "framework-x64-Tauri/Tauri-build/build-results.json"
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps({"status":"failed","phase":"dependency-install"}))
            row = next(r for r in summarize(root,{})["suites"]
                       if r["suite"]=="Tauri" and r["arch"]=="x64")
            self.assertEqual(row["status"],"failed")
            self.assertEqual(row["scenarios"][0]["phase"],"dependency-install")

    def test_ci_environment_does_not_change_historical_unit_tests(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ,
                {"GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_SHA": "a"*40}):
            historical = summarize(Path(tmp), {})
            self.assertFalse(historical["provenance_required"])
            self.assertTrue(all(row["status"] == "not-reached" for row in historical["suites"]))
            strict = summarize(Path(tmp), {}, strict=True)
            self.assertTrue(strict["provenance_required"])
            self.assertTrue(all(row["status"] == "blocked" for row in strict["suites"]))
            self.assertTrue(all("evidence" in row["detail"] for row in strict["suites"]))

    def test_malformed_framework_not_collector_crash(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "framework-x64-Tauri/Tauri-build/build-results.json"
            path.parent.mkdir(parents=True)
            path.write_text('{"status": "failed", "status": "passed"}')
            row = next(r for r in summarize(root,{})["suites"] if r["suite"]=="Tauri" and r["arch"]=="x64")
            self.assertEqual(row["status"],"blocked")
            self.assertFalse(row["required_gate"])

    def test_unsupported_required_check_never_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _, _, rel = next(expected_reports())
            path = root / rel
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps([{"name":"required","status":"unsupported"}]))
            row = summarize(root,{})["suites"][0]
            self.assertEqual(row["classification"],"UNSUPPORTED")
            self.assertFalse(row["required_gate"])

    def test_strict_missing_job_results_and_attempt(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            result = summarize(Path(tmp), {}, strict=True)
            self.assertIn("build",result["missing_job_results"])
            self.assertFalse(result["configured_suites_complete"])
            self.assertTrue(all(not row["required_gate"] for row in result["suites"]))
