"""Portable integrity checks; never evidence of a native reader pass."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1] / "app-workflows"


class ApplicationWorkflows(unittest.TestCase):
    def test_matrix(self):
        matrix = json.loads((ROOT / "matrix.json").read_text(encoding="utf-8"))
        tasks = matrix["tasks"]
        self.assertEqual(matrix["schema"], 1)
        self.assertEqual(len({t["id"] for t in tasks}), len(tasks))
        for task in tasks:
            self.assertEqual(set(task["applications"]), {"windows", "macos", "linux"})
            self.assertEqual(task["status"], "NOT_RUN")
            self.assertTrue(task["expected"] and task["actions"] and task["acceptance"])

    def test_terminal_emissions(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "emissions.jsonl"
            result = subprocess.run([sys.executable, str(ROOT / "terminal-producer.py"), str(path), "--delay", "0"], check=True, capture_output=True, text=True, timeout=5)
            events = [json.loads(line) for line in path.read_text().splitlines()]
            self.assertEqual([e["emission"] for e in events], list(range(1, 36)))
            self.assertEqual(result.stdout.splitlines(), [e["text"] for e in events])
            self.assertEqual(events[0]["text"], events[1]["text"])
            self.assertNotEqual(events[0]["emission"], events[1]["emission"])
            self.assertEqual(events[-1]["text"], "Synthetic final")

    def test_terminal_review_and_redraw(self):
        with tempfile.TemporaryDirectory() as tmp:
            for mode in ("review", "redraw"):
                path = Path(tmp) / (mode + ".jsonl")
                result = subprocess.run([sys.executable, str(ROOT / "terminal-producer.py"), str(path), "--delay", "0", "--mode", mode], check=True, capture_output=True, timeout=5)
                events = [json.loads(line) for line in path.read_text().splitlines()]
                self.assertEqual([e["emission"] for e in events], list(range(1, len(events) + 1)))
                if mode == "review":
                    self.assertEqual(len(events), 4)
                    self.assertTrue(events[1]["text"].endswith("end of logical line"))
                    self.assertGreater(len(events[1]["text"]), 100)
                else:
                    self.assertEqual([e["kind"] for e in events], ["overwrite", "overwrite", "line", "alternate-enter", "line", "alternate-exit", "line"])
                    self.assertIn(bytes.fromhex("1b5b3f3130343968"), result.stdout)
                    self.assertIn(bytes.fromhex("1b5b3f313034396c"), result.stdout)
                    self.assertTrue(result.stdout.rstrip().endswith(b"Synthetic final"))

    def test_fixture_inputs(self):
        self.assertEqual((ROOT / "alpha.txt").read_text().splitlines(), ["First synthetic sentence.", "Second synthetic sentence."])
        self.assertEqual((ROOT / "beta.txt").read_text().strip(), "Unchanged synthetic sentinel.")
        pgn = (ROOT / "games.pgn").read_text()
        self.assertEqual(pgn.count('[Event "AllAloud '), 2)
        self.assertIn("1. e4 d5 2. exd5 Qxd5 *", pgn)
        self.assertIn("1. d4 Nf6 2. c4 *", pgn)


if __name__ == "__main__":
    unittest.main()
