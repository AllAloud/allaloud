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


if __name__ == "__main__":
    unittest.main()
