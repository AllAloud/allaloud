"""Independent synthetic oracle controls; these are not native execution."""
import copy
import hashlib
import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from verify_native_speech_transcript import (PREFIX, PROFILE_PREFIX, ORIGIN_PREFIX, STAGES,
                                              fixture_expectation, verify, verify_run)

TEXTS = ["Alpha e\u0301 document", "Beta native 😀 text", "Gamma final paragraph"]


def fixture(case="completion", texts=TEXTS):
    texts = texts if case == "completion" else texts[:1]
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


# Explicit golden values, not calculated from the verifier under test.
PID = 5608
TITLE = "AllAloud-IA2-fixture-5608-1796767151366928200"
ORIGIN = ORIGIN_PREFIX + json.dumps({"title": TITLE, "pid": PID})
EXPECTED = [
    "All Aloud dash IA 2 dash fixture dash 5 6 0 8 dash 1 7 9 6 7 6 7 1 5 1 3 6 6 9 2 8 2 0 0",
    "Alpha e\u0301 document",
    "Beta native GRINNING FACE text",
    "Gamma final paragraph",
]
ANCHORS = [(0, 0), (1, 46), (2, 65), (3, 87)]
SOURCE = "a" * 40
EXE = "B" * 64
PROFILE = {"voice_id": "exact-synthetic-token", "rate": 0, "volume": 100}


def sealed_fixture(directory, case="completion"):
    launch = {"pid": PID, "creation_utc": "original-child-creation",
              "image_path": "synthetic.exe", "exe_sha256": EXE,
              "launcher_pid": 12, "launcher_creation_utc": "original-launcher-creation",
              "launcher_session": 1}
    ready = {**launch, "retained_original_handle": True, "observer_pid": 13,
             "observer_creation_utc": "original-observer-creation"}
    finish = {"pid": PID, "creation_utc": launch["creation_utc"],
              "image_path": launch["image_path"], "exe_sha256": EXE,
              "observer_pid": 13, "status": "observed-original-exit",
              "forced": False, "exit_code": 0}
    manifest = {"source": SOURCE, "executable_sha256": EXE, "case": case,
                "native_protocol": "passed-process-pending-independent-review",
                "log_drain": "passed", "independent_observer": "original-exit-observed",
                "supervisor_release_utc": "original-release",
                "exit_code": 0, "selected_natural_voice": PROFILE["voice_id"]}
    intent = {key: launch[key] for key in ("launcher_pid", "launcher_creation_utc",
                                         "launcher_session", "image_path", "exe_sha256")}
    intent.update(source=SOURCE, observer_sha256="C" * 64, slot_start_utc="slot-start", case=case)
    preflight = {**intent, "observer_pid": ready["observer_pid"],
                 "observer_creation_utc": ready["observer_creation_utc"],
                 "retained_launcher_handle": True}
    manifest.update(observer_sha256="C" * 64, observer_preflight="passed",
                    observer_preflight_elapsed_ms=900, child_readiness_elapsed_ms=130,
                    private_job_contract="v1", job_containment="assigned-before-release",
                    job_active_before_release=1, job_active_after_reader_exit=0,
                    job_drain="observed-empty", fixture_scratch_cleanup="empty")
    for name, receipt in (("launch-intent", intent), ("observer-preflight", preflight),
                          ("launch-receipt", launch), ("observer-ready", ready),
                          ("observer-finish", finish), ("run-manifest", manifest)):
        (directory / (name + ".json")).write_text(json.dumps(receipt), encoding="utf-8")
    for name in ("fixture-temp", "observer-temp"):
        (directory / name).mkdir()
    anchors = ["native terminal anchor: line=%s utf8=%s" % anchor
               for anchor in ANCHORS] if case != "interruption" else []
    (directory / "stderr.txt").write_text(
        "\n".join([ORIGIN, PROFILE_PREFIX + json.dumps(PROFILE),
                   log(fixture("completion" if case == "preview" else case, EXPECTED)), *anchors]), encoding="utf-8")
    (directory / "stdout.txt").write_text("", encoding="utf-8")


UI_SHA = "E" * 64


def preview_fixture(directory):
    sealed_fixture(directory, "preview")
    ui = {"pid": 100, "reader_pid": PID, "creation_filetime": "123456789"}
    for name, receipt in (("ui-launch", ui),
                          ("ui-ready", {**ui, "retained_original_handle": True})):
        (directory / (name + ".json")).write_text(json.dumps(receipt), encoding="utf-8")
    for name, fields in (
        ("run-manifest", {"ui_cleanup": "original-clean-exit-observed", "ui_executable_sha256": UI_SHA}),
        ("launch-intent", {"ui_executable_sha256": UI_SHA}),
        ("observer-finish", {"ui_pid": 100, "ui_creation_filetime": ui["creation_filetime"],
                             "ui_forced": False, "ui_exit_code": 0, "ui_executable_sha256": UI_SHA}),
    ):
        path = directory / (name + ".json")
        path.write_text(json.dumps({**json.loads(path.read_text(encoding="utf-8")), **fields}), encoding="utf-8")
    with (directory / "stderr.txt").open("a", encoding="utf-8") as stream:
        stream.write("\nprivate preview original reading owner released; original selected manager retained"
                     "\nprivate preview original document/browser released and selected endpoint ready"
                     "\nprivate preview actual Settings Center DialogShown terminal"
                     "\nprivate preview original selected modal owner drained; no ordinary input rearm\n")


class SealedReaderTests(unittest.TestCase):
    def test_pending_guest_requires_fresh_exact_foreground_receipt(self):
        test_hash = "D" * 64
        with TemporaryDirectory() as root:
            directory = Path(root)
            sealed_fixture(directory)
            with self.assertRaises(ValueError):
                verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA, test_hash)
            receipt = {"source": SOURCE, "architecture": "arm64", "session": 1, "pid": 44,
                       "creation_utc": "original helper", "ui_executable_sha256": UI_SHA, "test_sha256": test_hash,
                       "shown": True, "clean_exit": True, "stdout_eof": True, "stderr_eof": True,
                       "forced": False, "exit_code": 0}
            def bind():
                raw = json.dumps(receipt).encode()
                (directory / "guest-foreground.json").write_bytes(raw)
                fields = {"guest_foreground_sha256": hashlib.sha256(raw).hexdigest(),
                          "guest_foreground_test_sha256": test_hash, "ui_executable_sha256": UI_SHA}
                for name in ("run-manifest.json", "launch-intent.json"):
                    path = directory / name
                    path.write_text(json.dumps({**json.loads(path.read_text(encoding="utf-8")), **fields}), encoding="utf-8")
            bind()
            self.assertEqual(verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA, test_hash)["guest_foreground"], "passed")
            with self.assertRaises(ValueError):
                verify_run(directory, SOURCE, EXE, PROFILE)
            for field, value in (("shown", False), ("forced", True), ("session", 2),
                                 ("ui_executable_sha256", "0" * 64), ("test_sha256", "0" * 64)):
                old = receipt[field]
                receipt[field] = value
                bind()
                with self.assertRaises(ValueError):
                    verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA, test_hash)
                receipt[field] = old

    def test_golden_fixture_independent_title_and_utf8_anchors(self):
        expected, offsets = fixture_expectation(ORIGIN, PID)
        self.assertEqual(expected, EXPECTED)
        self.assertEqual(list(enumerate(offsets)), ANCHORS)
        for invalid in ("", ORIGIN + "\n" + ORIGIN,
                        ORIGIN_PREFIX + json.dumps({"title": TITLE, "pid": 1}),
                        ORIGIN_PREFIX + json.dumps({"title": "other", "pid": PID})):
            with self.assertRaises(ValueError):
                fixture_expectation(invalid, PID)

    def test_completion_and_interruption_complete_receipt_sets(self):
        for case, count in (("completion", 4), ("interruption", 1)):
            with self.subTest(case=case), TemporaryDirectory() as root:
                directory = Path(root)
                sealed_fixture(directory, case)
                result = verify_run(directory, SOURCE, EXE, PROFILE)
                self.assertEqual(result["operations"], count)
                self.assertEqual(result["terminal_anchors"], 4 if case == "completion" else 0)
                self.assertEqual(result["sealed_run_receipts"], "passed")
                self.assertEqual(result["acoustic"], "not-established-by-transcript")

    def test_original_job_must_be_empty_without_emergency_retirement(self):
        with TemporaryDirectory() as root:
            directory = Path(root)
            sealed_fixture(directory)
            path = directory / "run-manifest.json"
            original = json.loads(path.read_text(encoding="utf-8"))
            for field, value in (("private_job_contract", None),
                                 ("job_containment", None),
                                 ("job_active_before_release", 2),
                                 ("job_active_after_reader_exit", 1),
                                 ("job_drain", None),
                                 ("job_emergency_retirement", "observed-empty")):
                invalid = {**original, field: value}
                if value is None:
                    invalid.pop(field)
                path.write_text(json.dumps(invalid), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "private job drain"):
                    verify_run(directory, SOURCE, EXE, PROFILE)
            path.write_text(json.dumps(original), encoding="utf-8")
            self.assertEqual(verify_run(directory, SOURCE, EXE, PROFILE)["operations"], 4)

    def test_cold_prelaunch_budget_is_distinct_from_live_child_gate(self):
        with TemporaryDirectory() as root:
            directory = Path(root)
            sealed_fixture(directory)
            path = directory / "run-manifest.json"
            receipt = json.loads(path.read_text(encoding="utf-8"))
            receipt["observer_preflight_elapsed_ms"] = 29999
            receipt["child_readiness_elapsed_ms"] = 14999
            path.write_text(json.dumps(receipt), encoding="utf-8")
            self.assertEqual(verify_run(directory, SOURCE, EXE, PROFILE)["operations"], 4)
            receipt["child_readiness_elapsed_ms"] = 15000
            path.write_text(json.dumps(receipt), encoding="utf-8")
            with self.assertRaises(ValueError):
                verify_run(directory, SOURCE, EXE, PROFILE)

    def test_rejects_wrong_process_forced_exit_or_missing_gate(self):
        mutations = [("observer-preflight", "observer_pid", 99),
                     ("observer-preflight", "retained_launcher_handle", False),
                     ("launch-intent", "launcher_session", 99),
                     ("run-manifest", "observer_preflight_elapsed_ms", 30000),
                     ("run-manifest", "child_readiness_elapsed_ms", 15000),
                     ("observer-ready", "pid", 99),
                     ("observer-ready", "retained_original_handle", False),
                     ("observer-finish", "forced", True),
                     ("observer-finish", "exit_code", 1),
                     ("run-manifest", "supervisor_release_utc", None),
                     ("run-manifest", "fixture_scratch_cleanup", None),
                     ("run-manifest", "fixture_scratch_cleanup", "unknown"),
                     ("run-manifest", "native_protocol", "fixture-cleanup-unestablished")]
        for name, key, value in mutations:
            with self.subTest(name=name, key=key), TemporaryDirectory() as root:
                directory = Path(root)
                sealed_fixture(directory)
                path = directory / (name + ".json")
                receipt = json.loads(path.read_text(encoding="utf-8"))
                receipt[key] = value
                path.write_text(json.dumps(receipt), encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify_run(directory, SOURCE, EXE, PROFILE)

    def test_rejects_residue_wrong_text_and_anchor(self):
        for mode in ("residual", "wrong-text", "wrong-anchor", "missing-anchor"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                directory = Path(root)
                sealed_fixture(directory)
                path = directory / "stderr.txt"
                if mode == "residual":
                    (directory / "fixture-temp" / "owned-residual").touch()
                elif mode == "wrong-text":
                    path.write_text(path.read_text(encoding="utf-8").replace("GRINNING FACE", "wrong"), encoding="utf-8")
                elif mode == "wrong-anchor":
                    path.write_text(path.read_text(encoding="utf-8").replace("line=2 utf8=65", "line=2 utf8=64"), encoding="utf-8")
                else:
                    path.write_text("\n".join(line for line in path.read_text(encoding="utf-8").splitlines()
                                               if not line.startswith("native terminal anchor: line=0")), encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify_run(directory, SOURCE, EXE, PROFILE)

    def test_private_preview_requires_independent_helper_and_real_modal_terminal(self):
        with TemporaryDirectory() as root:
            directory = Path(root)
            preview_fixture(directory)
            result = verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA)
            self.assertEqual(result["operations"], 4)
            self.assertEqual(result["private_modal_transition"], "passed")
            self.assertEqual(result["settings_apply_and_restart"], "not-established-by-transition")
            for digest in (None, "D" * 64):
                with self.assertRaises(ValueError):
                    verify_run(directory, SOURCE, EXE, PROFILE, digest)
            path = directory / "stderr.txt"
            path.write_text(path.read_text(encoding="utf-8").replace("private preview actual Settings Center DialogShown terminal", "missing terminal"), encoding="utf-8")
            with self.assertRaises(ValueError):
                verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA)

    def test_preview_refuses_foreign_or_forced_helper(self):
        for field, value in (("ui_pid", 999), ("ui_forced", True), ("ui_exit_code", 1)):
            with self.subTest(field=field), TemporaryDirectory() as root:
                directory = Path(root)
                preview_fixture(directory)
                path = directory / "observer-finish.json"
                receipt = json.loads(path.read_text(encoding="utf-8"))
                receipt[field] = value
                path.write_text(json.dumps(receipt), encoding="utf-8")
                with self.assertRaises(ValueError):
                    verify_run(directory, SOURCE, EXE, PROFILE, UI_SHA)

    def test_refuses_unapproved_source_and_missing_independent_voice(self):
        with TemporaryDirectory() as root:
            directory = Path(root)
            sealed_fixture(directory)
            for source, exe, profile in (("c" * 40, EXE, PROFILE),
                                         (SOURCE, "d" * 64, PROFILE),
                                         (SOURCE, EXE, None)):
                with self.assertRaises(ValueError):
                    verify_run(directory, source, exe, profile)


if __name__ == "__main__":
    unittest.main()
