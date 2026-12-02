import json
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
