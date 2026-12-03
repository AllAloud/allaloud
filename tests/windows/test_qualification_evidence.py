import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from qualification_evidence import validate_artifact, validate_rows

class EvidenceTests(unittest.TestCase):
    def test_exact_attempt_and_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            (p / "report.json").write_bytes(b"[]")
            digest = hashlib.sha256(b"[]").hexdigest()
            m = dict(schema=1, commit="a"*40, run_id="42", run_attempt="2",
                     architecture="arm64", os_architecture="arm64", shell_architecture="x64",
                     machine=43620, build_profile="release", compiler="rustc", os_build="26100",
                     interactive=True, session=2, compiled_commit="b"*40, build_inputs="c"*64,
                     executable_hashes={n:"d"*64 for n in ("okur.exe","okur-ui.exe","okur-lab.exe")},
                     files={"report.json":digest})
            (p / "qualification-evidence.json").write_text(json.dumps(m))
            self.assertIsNone(validate_artifact(p, "arm64", "a"*40, "42", "2"))
            self.assertIn("run_attempt", validate_artifact(p, "arm64", "a"*40, "42", "1"))
            self.assertIn("commit", validate_artifact(p, "arm64", "b"*40, "42", "2"))
            (p / "report.json").write_bytes(b"changed")
            self.assertIn("checksum", validate_artifact(p, "arm64", "a"*40, "42", "2"))
            (p / "extra").touch()
            self.assertIn("inventory", validate_artifact(p, "arm64", "a"*40, "42", "2"))

    def test_invalid_and_missing_rows(self):
        for rows in ([], [{"name":"a","status":"unknown"}],
                     [{"name":"a","status":"passed"},{"name":"a","status":"failed"}]):
            with self.assertRaises(ValueError):
                validate_rows(rows)
        with self.assertRaisesRegex(ValueError, "missing expected"):
            validate_rows([{"name":"a","status":"passed"}], ["a","b"])
        validate_rows([{"name":"a","status":"passed"},{"name":"info","status":"info"}], ["a"])
