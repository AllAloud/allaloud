import unittest
from parity_report import evaluate

BASE = {"steps": {"a/s1":"match","b/s2":"mismatch","c/s3":"accepted divergence","d/s4":"spoken only"},
        "matched_steps":1,"total_steps":2,"accepted_divergences":1}
GOOD = """[MATCH] a/s1  (Tab)
[DIFF ] b/s2  (Tab)
[ACCEPTED] c/s3  (Tab)
JAWS spoken parity: 12487/13480 steps match exactly (evidence recorded through the speech recorder voice)
JAWS parity (Ia2): 1/2 steps match exactly; 1 accepted divergences not counted (0 scenarios could not run)
"""

class ParityTests(unittest.TestCase):
    def test_complete(self):
        self.assertEqual(evaluate(GOOD, BASE)["status"], "passed")

    def test_same_aggregate_hides_regression(self):
        swapped = GOOD.replace("[MATCH] a","[DIFF ] a").replace("[DIFF ] b","[MATCH] b")
        r = evaluate(swapped, BASE)
        self.assertEqual(r["status"], "failed")
        self.assertEqual(r["regressions"], ["a/s1"])
        self.assertEqual(r["improvements"], ["b/s2"])

    def test_missing_and_duplicate_steps(self):
        self.assertEqual(evaluate(GOOD.replace("[MATCH] a/s1  (Tab)\n",""), BASE)["status"], "failed")
        self.assertEqual(evaluate(GOOD+"[MATCH] a/s1  (Tab)\n", BASE)["status"], "failed")

    def test_errors_and_spoken_floor(self):
        self.assertEqual(evaluate(GOOD.replace("12487/13480","12486/13480"), BASE)["status"], "failed")
        self.assertEqual(evaluate(GOOD+"[ERROR] scenario failed\n", BASE)["status"], "failed")
        self.assertEqual(evaluate(GOOD.replace("(0 scenarios","(1 scenarios"), BASE)["status"], "failed")
