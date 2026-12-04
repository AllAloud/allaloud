import copy
import unittest
from migration_evidence import validate

IDENTITY = {"reader_sha":"a"*40,"run_id":"42","run_attempt":"1","architecture":"arm64","scenario_id":"fixture-action"}
EVENTS = [{"event_id":"fixture-1:1","kind":"activation","value":""}]
CMD = {"command_id":"command-1","scope_id":"window-1","scope_revision":2,"provider_id":"uia-1",
       "source_id":"source-1","outcome":"executed","action_outcome":"applied",
       "fixture_event_ids":["fixture-1:1"],"protected":False}
PLAN = {"command-1":{"outcome":"executed","action_outcome":"applied","fixture_event_ids":["fixture-1:1"],"scope_revision":2}}
EXPORT = dict(IDENTITY,schema=1,commands=[CMD],speech_observations=1,acoustic_status="blocked")

class MigrationEvidenceTests(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(validate(EXPORT, EVENTS, IDENTITY, PLAN), [])
    def test_missing_and_duplicate(self):
        for journal in ([], EVENTS*2):
            self.assertTrue(validate(EXPORT, journal, IDENTITY, PLAN))
        changed = copy.deepcopy(EXPORT)
        changed["commands"] *= 2
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
    def test_stale_scope_and_attempt(self):
        changed = copy.deepcopy(EXPORT)
        changed["commands"][0]["scope_revision"] = 1
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
        changed["run_attempt"] = "2"
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
    def test_cancelled_action_and_protected_payload(self):
        changed = copy.deepcopy(EXPORT)
        changed["commands"][0]["outcome"] = "cancelled"
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
        changed["commands"][0]["outcome"] = "executed"
        changed["commands"][0]["protected"] = True
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
        changed["commands"][0]["protected_text"] = "synthetic"
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
    def test_callback_is_not_acoustic(self):
        changed = copy.deepcopy(EXPORT)
        changed["acoustic_status"] = "observed"
        self.assertTrue(validate(changed, EVENTS, IDENTITY, PLAN))
