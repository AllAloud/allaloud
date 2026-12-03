import json
import tempfile
import unittest
from pathlib import Path
from workload_report import summarize, runtime_stages


class WorkloadTests(unittest.TestCase):
    def test_missing_and_partial(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LargeDocument").mkdir()
            (root / "LargeDocument/live-results.json").write_text(json.dumps([
                {"name":"large-start-00","status":"passed","metrics":{"command_to_speech_log_ms":20}},
                {"name":"large-start-01","status":"failed","metrics":{}}
            ]))
            result = summarize(root)["large_document"]
            self.assertEqual(result["start"]["n"], 1)
            self.assertEqual(result["start"]["not_reached"], 8)
            self.assertIsNone(result["end"]["p95"])

    def test_runtime_stages(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "debug.log"
            path.write_text('x DEBUG engine: event read event="focus" us=100\n'
                            'x DEBUG engine: key key=Tab waited_us=4 held_us=8\n'
                            'x DEBUG events: runtime event dequeued event="focus" queue_wait_us=25 depth=3 live=false\n')
            result = runtime_stages(path)
            self.assertEqual(result["event read"]["p95"], 100)
            self.assertEqual(result["key wait plus engine"]["p99"], 12)
            self.assertEqual(result["runtime queue wait"]["max"], 25)
            self.assertEqual(result["runtime queue depth observed"]["unit"], "items")
            self.assertEqual(result["runtime queue depth observed"]["max"], 3)
