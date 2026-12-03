import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from qualification_evidence import validate_artifact, validate_rows, validate_live_environment, strict_json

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

    def test_running_reader_architecture(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            env = dict(native_machine=43620, session=2, interactive=True, input_desktop="Default",
                       thread_desktop="Default", os_build="26100", qpc_frequency=10_000_000)
            (p / "native-environment.json").write_text(json.dumps(env))
            proc = dict(role="reader", native_machine=43620, process_machine=0, effective_machine=43620,
                        emulated=False, session=2)
            (p / "process-architecture.jsonl").write_text(json.dumps(proc))
            self.assertIsNone(validate_live_environment(p, "arm64"))
            proc.update(process_machine=34404, effective_machine=34404, emulated=True)
            (p / "process-architecture.jsonl").write_text(json.dumps(proc))
            self.assertIn("execution architecture", validate_live_environment(p, "arm64"))
            self.assertIn("desktop or OS", validate_live_environment(p, "x64"))

    def test_reject_ambiguous_json(self):
        for text in ('{"status":"passed","status":"failed"}', '{"latency":NaN}', '{"nested":{"a":1,"a":2}}'):
            with self.assertRaises(ValueError):
                strict_json(text)

    def test_required_info_cannot_shadow_failure(self):
        for rows in ([{"name":"x","status":"info"}],
                     [{"name":"x","status":"passed"},{"name":"x","status":"info"}]):
            with self.assertRaises(ValueError):
                validate_rows(rows, ["x"])
