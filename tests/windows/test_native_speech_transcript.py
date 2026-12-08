"""Independent synthetic oracle controls; these are not native execution."""
import copy
import json
import unittest
from verify_native_speech_transcript import PREFIX, PROFILE_PREFIX, STAGES, verify

TEXTS = ["Alpha e\u0301 document", "Beta native 😀 text", "Gamma final paragraph"]


def fixture(case="completion"):
    texts = TEXTS if case == "completion" else TEXTS[:1]
    records = []
    for index, text in enumerate(texts, start=1):
        for stage in STAGES:
            event = dict(stage=stage, tag=index, epoch=2, document_epoch=3,
                         manager_revision=4, stream=1)
            if stage == "submitted":
                event["text"] = text
            if stage == "drained":
                event["outcome"] = "completed" if case == "completion" else "cancelled"
            records.append(event)
    return records


def log(records):
    return "\n".join(PREFIX + json.dumps(r, ensure_ascii=False) for r in records)


class NativeSpeechTranscriptTests(unittest.TestCase):
    def test_exact_order_and_native_stream_number_reuse(self):
        result = verify(log(fixture()), TEXTS)
        self.assertEqual(result["operations"], 3)
        self.assertEqual(result["receipts"], 12)
        self.assertEqual(result["acoustic"], "not-established-by-transcript")

    def test_rejects_missing_extra_reordered_and_duplicate_operations(self):
        valid = fixture()
        invalid = [valid[:-1], valid + valid[:4], valid[4:8] + valid[:4] + valid[8:],
                   valid[:4] + valid[:4] + valid[8:]]
        for events in invalid:
            with self.subTest(events=len(events)), self.assertRaises(ValueError):
                verify(log(events), TEXTS)

    def test_rejects_incorrect_text_identity_terminal_and_event_order(self):
        for index, key, value in [(0, "text", "wrong"),
                                  (1, "stream", 2),
                                  (2, "epoch", 99),
                                  (3, "outcome", "unknown"),
                                  (2, "stage", "started")]:
            events = copy.deepcopy(fixture())
            events[index][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify(log(events), TEXTS)

    def test_interruption_requires_original_started_cancelled_stream_only(self):
        result = verify(log(fixture("interruption")), TEXTS, "interruption")
        self.assertEqual(result["operations"], 1)
        for events in (fixture(), fixture("interruption")[:-2]):
            with self.assertRaises(ValueError):
                verify(log(events), TEXTS, "interruption")

    def test_exact_observed_profile_is_verified_independently(self):
        expected = {"voice_id": "exact-synthetic-token", "rate": 0, "volume": 100}
        observed = PROFILE_PREFIX + json.dumps(expected) + "\n"
        result = verify(observed + log(fixture()), TEXTS, expected_profile=expected)
        self.assertEqual(result["selected_profile"], "passed")

    def test_profile_refuses_missing_duplicate_and_mismatched_identity(self):
        expected = {"voice_id": "exact-synthetic-token", "rate": 0, "volume": 100}
        matching = PROFILE_PREFIX + json.dumps(expected) + "\n"
        wrong = PROFILE_PREFIX + json.dumps({**expected, "voice_id": "other"}) + "\n"
        boolean_rate = PROFILE_PREFIX + json.dumps({**expected, "rate": False}) + "\n"
        for prefix in ("", matching + matching, wrong, boolean_rate):
            with self.subTest(prefix=prefix), self.assertRaises(ValueError):
                verify(prefix + log(fixture()), TEXTS, expected_profile=expected)

    def test_requires_nonempty_expected_and_receipts(self):
        with self.assertRaises(ValueError):
            verify(log(fixture()), [])
        with self.assertRaises(ValueError):
            verify("no receipts", TEXTS)


if __name__ == "__main__":
    unittest.main()
