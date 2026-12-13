"""Independent private restart controls; never launch a native reader."""
import hashlib
import json
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from test_native_speech_transcript import SOURCE, EXE, UI_SHA, PROFILE, preview_fixture
from verify_native_speech_transcript import PROFILE_PREFIX
from verify_native_profile_restart import MARKER, profile, read_profile, verify_saved, verify_restart

VOICE = r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2"
BEFORE = profile(VOICE, 0, 100)
AFTER = profile(VOICE, -2, 73)


def toml(selected):
    return ('speech_mode = "full"\n[voice]\nsynthesizer = "sapi5"\nvoice = '
            + json.dumps(selected["voice_id"]) + "\nrate = " + str(selected["rate"])
            + "\nvolume = " + str(selected["volume"]) + "\n").encode()


def update(path, values):
    path.write_text(json.dumps({**json.loads(path.read_text(encoding="utf-8")), **values}), encoding="utf-8")


def private_run(directory, initial, final, restart_hash=None, distinct=False):
    directory.mkdir()
    preview_fixture(directory)
    fields = {"selected_natural_voice": initial["voice_id"], "selected_rate": initial["rate"],
              "selected_volume": initial["volume"], "restart_saved_profile_sha256": restart_hash}
    for name in ("run-manifest.json", "launch-intent.json"):
        update(directory / name, fields)
    path = directory / "stderr.txt"
    path.write_text(path.read_text(encoding="utf-8").replace(
        PROFILE_PREFIX + json.dumps(PROFILE), PROFILE_PREFIX + json.dumps(initial)), encoding="utf-8")
    if distinct:
        for name in ("launch-receipt.json", "observer-ready.json", "observer-finish.json"):
            update(directory / name, {"creation_utc": "new-original-process-creation"})
    settings = directory / "preview-settings"
    settings.mkdir()
    (settings / "allaloud-private-selected-settings.marker").write_bytes(MARKER)
    (settings / "settings.toml").write_bytes(toml(final))
    (directory / "initial-private-settings.toml").write_bytes(toml(initial))


class RestartTests(unittest.TestCase):
    def test_actual_saved_byte_and_native_receipt_requirements(self):
        with TemporaryDirectory() as root:
            previous, restarted = Path(root) / "first", Path(root) / "second"
            private_run(previous, BEFORE, AFTER)
            saved, result = verify_saved(previous, SOURCE, EXE, UI_SHA, BEFORE, AFTER)
            self.assertEqual(saved, toml(AFTER))
            self.assertEqual(result["restart"], "not-yet-established")
            sha = result["saved_profile_sha256"]
            private_run(restarted, AFTER, AFTER, sha, distinct=True)
            result = verify_restart(previous, restarted, SOURCE, EXE, UI_SHA, BEFORE, AFTER, sha)
            self.assertEqual(result["restart"], "passed")
            self.assertEqual(result["acoustic"], "not-established-by-receipts")

    def test_refuses_wrong_marker_settings_and_independent_expectation(self):
        for mode in ("marker", "unchanged", "wrong-rate", "wrong-volume", "other-layer", "not-sapi", "expected-same"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                previous = Path(root) / "first"
                private_run(previous, BEFORE, AFTER)
                settings = previous / "preview-settings"
                path = settings / "settings.toml"
                if mode == "marker":
                    (settings / "allaloud-private-selected-settings.marker").write_bytes(b"other")
                elif mode == "unchanged":
                    path.write_bytes(toml(BEFORE))
                elif mode == "wrong-rate":
                    path.write_bytes(toml({**AFTER, "rate": -3}))
                elif mode == "wrong-volume":
                    path.write_bytes(toml({**AFTER, "volume": 74}))
                elif mode == "other-layer":
                    path.write_bytes(b'other = 1\n' + toml(AFTER))
                elif mode == "not-sapi":
                    path.write_bytes(toml(AFTER).replace(b'"sapi5"', b'"auto"'))
                with self.assertRaises(ValueError):
                    verify_saved(previous, SOURCE, EXE, UI_SHA, BEFORE, BEFORE if mode == "expected-same" else AFTER)

    def test_refuses_restart_without_exact_bytes_or_new_native_identity(self):
        for mode in ("digest", "initial-bytes", "final-bytes", "same-identity", "native-readback", "requested-profile"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                previous, restarted = Path(root) / "first", Path(root) / "second"
                private_run(previous, BEFORE, AFTER)
                sha = hashlib.sha256(toml(AFTER)).hexdigest()
                private_run(restarted, AFTER, AFTER, sha, distinct=mode != "same-identity")
                if mode == "digest":
                    sha = "0" * 64
                elif mode == "initial-bytes":
                    (restarted / "initial-private-settings.toml").write_bytes(toml(AFTER) + b"# not identical\n")
                elif mode == "final-bytes":
                    (restarted / "preview-settings/settings.toml").write_bytes(toml(AFTER) + b"# changed\n")
                elif mode == "native-readback":
                    path = restarted / "stderr.txt"
                    path.write_text(path.read_text(encoding="utf-8").replace(
                        PROFILE_PREFIX + json.dumps(AFTER), PROFILE_PREFIX + json.dumps(BEFORE)), encoding="utf-8")
                elif mode == "requested-profile":
                    update(restarted / "launch-intent.json", {"selected_rate": 0})
                with self.assertRaises(ValueError):
                    verify_restart(previous, restarted, SOURCE, EXE, UI_SHA, BEFORE, AFTER, sha)

    def test_valid_defaults_and_invalid_types(self):
        self.assertEqual(read_profile(toml(BEFORE).replace(b"rate = 0\nvolume = 100\n", b"")), BEFORE)
        for data in (toml(AFTER).replace(b"rate = -2", b"rate = true"),
                     toml(AFTER).replace(b"volume = 73", b"volume = 101")):
            with self.assertRaises(ValueError):
                read_profile(data)


SHOWN = "private settings-only actual Settings Center DialogShown"
DRAIN = "private settings-only original modal owner drained after Command"
INITIAL = "private_settings_initial_profile_json "
APPLIED = "private_settings_applied_profile_json "
SAVED = "private_settings_save_result_json "
REPORT = {"saved": 1, "failed": 0, "recovery_copy_failed": 0, "original_preservation_failed": 0}


def settings_run(directory, initial, final, restart_hash=None, distinct=False):
    private_run(directory, initial, final, restart_hash, distinct)
    launch = json.loads((directory / "launch-receipt.json").read_text())
    ready = json.loads((directory / "observer-ready.json").read_text())
    ui = json.loads((directory / "ui-ready.json").read_text())
    for name in ("run-manifest.json", "launch-intent.json"):
        update(directory / name, {"case": "settings-only",
                                  "settings_only_qualification": "supervised-modal-v1"})
    modal = {"reader_pid": launch["pid"], "reader_creation_utc": launch["creation_utc"],
             "observer_pid": ready["observer_pid"], "ui_pid": ui["pid"],
             "ui_creation_filetime": ui["creation_filetime"], "slot_start_utc": "slot-start",
             "slot_elapsed_ms": 15000, "deadline_slot_ms": 315000}
    (directory / "settings-modal-ready.json").write_text(json.dumps(modal))
    for name in ("run-manifest.json", "observer-finish.json"):
        update(directory / name, {"modal_slot_elapsed_ms": 15000,
                                  "modal_deadline_slot_ms": 315000,
                                  "modal_exit_slot_ms": 110000})
    log = [INITIAL + json.dumps(initial), SHOWN]
    if initial != final:
        log.extend([APPLIED + json.dumps(final), SAVED + json.dumps(REPORT)])
    log.append(DRAIN)
    (directory / "stderr.txt").write_text("\n".join(log) + "\n")


class SettingsOnlyTests(unittest.TestCase):
    def test_longer_modal_apply_and_restart(self):
        with TemporaryDirectory() as root:
            first, second = Path(root) / "first", Path(root) / "second"
            settings_run(first, BEFORE, AFTER)
            _, result = verify_saved(first, SOURCE, EXE, UI_SHA, BEFORE, AFTER, settings_only=True)
            sha = result["saved_profile_sha256"]
            settings_run(second, AFTER, AFTER, sha, distinct=True)
            result = verify_restart(first, second, SOURCE, EXE, UI_SHA, BEFORE, AFTER, sha,
                                    settings_only=True)
            self.assertEqual(result["restart"], "passed")
            # A settings-only receipt cannot silently qualify integrated reading.
            with self.assertRaises(ValueError):
                verify_saved(first, SOURCE, EXE, UI_SHA, BEFORE, AFTER)

    def test_refuses_missing_foreign_late_or_renewed_modal(self):
        for mode in ("absent", "foreign-reader", "foreign-observer", "foreign-ui",
                     "wrong-slot", "late", "renewed", "exit-after-cap", "wrong-finish",
                     "duplicate", "missing-shown", "reading-receipts", "missing-drain"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                first = Path(root) / "first"
                settings_run(first, BEFORE, AFTER)
                modal = first / "settings-modal-ready.json"
                log = first / "stderr.txt"
                if mode == "absent":
                    modal.unlink()
                elif mode == "foreign-reader":
                    update(modal, {"reader_pid": 99})
                elif mode == "foreign-observer":
                    update(modal, {"observer_pid": 99})
                elif mode == "foreign-ui":
                    update(modal, {"ui_creation_filetime": "999"})
                elif mode == "wrong-slot":
                    update(modal, {"slot_start_utc": "other"})
                elif mode in ("late", "renewed"):
                    seen = 90000 if mode == "late" else 15000
                    limit = seen + (300000 if mode == "late" else 301000)
                    update(modal, {"slot_elapsed_ms": seen, "deadline_slot_ms": limit})
                    for name in ("run-manifest.json", "observer-finish.json"):
                        update(first / name, {"modal_slot_elapsed_ms": seen, "modal_deadline_slot_ms": limit})
                elif mode == "exit-after-cap":
                    for name in ("run-manifest.json", "observer-finish.json"):
                        update(first / name, {"modal_exit_slot_ms": 315001})
                elif mode == "wrong-finish":
                    update(first / "observer-finish.json", {"modal_deadline_slot_ms": 320000})
                elif mode == "duplicate":
                    log.write_text(log.read_text().replace(SHOWN, SHOWN + "\n" + SHOWN))
                elif mode == "missing-shown":
                    log.write_text(log.read_text().replace(SHOWN, "not shown"))
                elif mode == "reading-receipts":
                    log.write_text(log.read_text() + PROFILE_PREFIX + json.dumps(BEFORE))
                elif mode == "missing-drain":
                    log.write_text(log.read_text().replace(DRAIN, "interrupted"))
                with self.assertRaises(ValueError):
                    verify_saved(first, SOURCE, EXE, UI_SHA, BEFORE, AFTER, settings_only=True)

    def test_refuses_byte_change_without_exact_native_apply_and_save(self):
        for mode in ("no-apply", "wrong-profile", "duplicate-apply", "no-save", "save-failed",
                     "backup-failed", "out-of-order", "wrong-readback", "forced", "unchanged"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                first = Path(root) / "first"
                settings_run(first, BEFORE, AFTER)
                log = first / "stderr.txt"
                text = log.read_text()
                apply_line = APPLIED + json.dumps(AFTER)
                save_line = SAVED + json.dumps(REPORT)
                if mode == "no-apply":
                    text = text.replace(apply_line, "")
                elif mode == "wrong-profile":
                    text = text.replace(apply_line, APPLIED + json.dumps(BEFORE))
                elif mode == "duplicate-apply":
                    text = text.replace(apply_line, apply_line + "\n" + apply_line)
                elif mode == "no-save":
                    text = text.replace(save_line, "")
                elif mode in ("save-failed", "backup-failed"):
                    field = "failed" if mode == "save-failed" else "recovery_copy_failed"
                    text = text.replace(save_line, SAVED + json.dumps({**REPORT, field: 1}))
                elif mode == "out-of-order":
                    text = text.replace(apply_line + "\n" + save_line, save_line + "\n" + apply_line)
                elif mode == "wrong-readback":
                    text = text.replace(INITIAL + json.dumps(BEFORE), INITIAL + json.dumps(AFTER))
                elif mode == "forced":
                    update(first / "observer-finish.json", {"forced": True})
                elif mode == "unchanged":
                    (first / "preview-settings/settings.toml").write_bytes(toml(BEFORE))
                log.write_text(text)
                with self.assertRaises(ValueError):
                    verify_saved(first, SOURCE, EXE, UI_SHA, BEFORE, AFTER, settings_only=True)

    def test_restart_refuses_new_apply_or_cross_case(self):
        for mode in ("apply", "cross-case", "same-original", "different-bytes"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                first, second = Path(root) / "first", Path(root) / "second"
                settings_run(first, BEFORE, AFTER)
                sha = hashlib.sha256(toml(AFTER)).hexdigest()
                if mode == "cross-case":
                    private_run(second, AFTER, AFTER, sha, distinct=True)
                else:
                    settings_run(second, AFTER, AFTER, sha, distinct=mode != "same-original")
                if mode == "apply":
                    log = second / "stderr.txt"
                    log.write_text(log.read_text().replace(DRAIN, APPLIED + json.dumps(AFTER) + "\n" + DRAIN))
                elif mode == "different-bytes":
                    (second / "preview-settings/settings.toml").write_bytes(toml(AFTER) + b"# extra\n")
                with self.assertRaises(ValueError):
                    verify_restart(first, second, SOURCE, EXE, UI_SHA, BEFORE, AFTER, sha,
                                   settings_only=True)


if __name__ == "__main__":
    unittest.main()
