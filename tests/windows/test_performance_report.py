import unittest
from performance_report import percentile, summarize


class ReportTests(unittest.TestCase):
    def test_percentile(self):
        self.assertIsNone(percentile([], .95))
        self.assertEqual(percentile([3, 1, 2], .5), 2)
        self.assertEqual(percentile(list(range(1, 101)), .99), 99)

    def test_partial_result_not_misreported(self):
        report = summarize([
            {"name": "focus-sample-000", "status": "passed",
             "metrics": {"command_to_speech_log_ms": 15, "matching_entries": 2,
                         "working_set_bytes": 100, "cpu_seconds": .2}},
            {"name": "focus-sample-001", "status": "failed", "metrics": {}},
        ])
        self.assertEqual(report["passed"], 1)
        self.assertEqual(report["failed"], 1)
        self.assertEqual(report["not_reached"], 28)
        self.assertEqual(report["duplicate_matching_entries_observed"], 1)
        self.assertEqual(report["p99_ms"], 15)

    def test_empty_result(self):
        self.assertEqual(summarize([])["not_reached"], 30)
        self.assertIsNone(summarize([])["p50_ms"])

    def test_independent_focus_timing_denominator(self):
        rows = [{"name": "focus-sample-000", "status": "passed",
                 "metrics": {"command_to_speech_log_ms": 20,
                             "fixture_focus_to_speech_log_ms": 8,
                             "matching_entries": 1, "working_set_bytes": 10,
                             "cpu_seconds": .1}}]
        timing = summarize(rows)["independent_fixture_focus_timing"]
        self.assertEqual(timing["valid_samples"], 1)
        self.assertEqual(timing["p95_ms"], 8)


    def test_runner_intervention_does_not_become_latency(self):
        rows = [{"name":"focus-sample-000","status":"passed",
                 "metrics":{"command_to_speech_log_ms":3000,
                            "fixture_focus_to_speech_log_ms":40,
                            "runner_repair_during_action":True,
                            "working_set_bytes":100,"cpu_seconds":1}}]
        report = summarize(rows)
        self.assertEqual(report["passed"],1)
        self.assertEqual(report["valid_latency_samples"],0)
        self.assertEqual(report["samples_interrupted_by_runner_repair"],1)
        self.assertEqual(report["independent_fixture_focus_timing"]["valid_samples"],0)
