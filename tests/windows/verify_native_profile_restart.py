"""Review exact private settings persistence and a subsequent native restart.

This tool never launches the reader or edits a settings file. The two profiles
must be chosen independently before the tests. A successful result still does
not certify acoustic quality, physical input or coexistence.
"""
import argparse
import hashlib
import json
import re
import tomllib
from pathlib import Path

from verify_native_speech_transcript import decode_json, read_bounded, require, verify_run

MARKER = b"allaloud-private-selected-settings-v1\n"
TOKEN = re.compile(r"HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\TokenEnums\\NaturalVoiceEnumerator\\MicrosoftWindows\.Voice\.[A-Za-z0-9.-]+")


def profile(voice, rate, volume):
    require(isinstance(voice, str) and TOKEN.fullmatch(voice) is not None
            and type(rate) is int and -10 <= rate <= 10
            and type(volume) is int and 0 <= volume <= 100,
            "independent exact natural profile invalid")
    return {"voice_id": voice, "rate": rate, "volume": volume}


def private_bytes(path, limit=65536):
    require(not path.is_symlink() and path.is_file() and 0 < path.stat().st_size <= limit,
            "private profile file missing or oversized")
    content = path.read_bytes()
    require(0 < len(content) <= limit, "private profile size changed")
    return content


def read_profile(content):
    saved = tomllib.loads(content.decode("utf-8"))
    require(set(saved) <= {"speech_mode", "voice"} and saved.get("speech_mode", "full") == "full",
            "private settings scope changed")
    voice = saved.get("voice")
    require(isinstance(voice, dict) and voice.get("synthesizer") == "sapi5",
            "private SAPI profile missing")
    return profile(voice.get("voice"), voice.get("rate", 0), voice.get("volume", 100))


def saved_and_initial(directory):
    settings = directory / "preview-settings"
    require(not directory.is_symlink() and not settings.is_symlink() and settings.is_dir(),
            "original private settings directory absent")
    require(private_bytes(settings / "allaloud-private-selected-settings.marker", 128) == MARKER,
            "exact private marker mismatch")
    return (private_bytes(settings / "settings.toml"),
            private_bytes(directory / "initial-private-settings.toml"))


def verify_saved(directory, source, exe, ui, before, after, foreground_test=None, settings_only=False):
    require(before != after, "a different independent profile is required to qualify persistence")
    case = "settings-only" if settings_only else "preview"
    result = verify_run(directory, source, exe, before, ui, foreground_test, case)
    require(result["case"] == case, "first private modal run required")
    if settings_only:
        lines = read_bounded(directory / "stderr.txt").splitlines()
        applied_prefix = "private_settings_applied_profile_json "
        save_prefix = "private_settings_save_result_json "
        applied = [(i, decode_json(line[len(applied_prefix):])) for i, line in enumerate(lines)
                   if line.startswith(applied_prefix)]
        saves = [(i, decode_json(line[len(save_prefix):])) for i, line in enumerate(lines)
                 if line.startswith(save_prefix)]
        require(len(applied) == len(saves) == 1
                and isinstance(applied[0][1], dict)
                and type(applied[0][1].get("rate")) is int
                and type(applied[0][1].get("volume")) is int
                and applied[0][1] == after,
                "exact original native Applied receipt missing")
        report = saves[0][1]
        require(isinstance(report, dict)
                and set(report) == {"saved", "failed", "recovery_copy_failed", "original_preservation_failed"}
                and all(type(v) is int for v in report.values())
                and report["saved"] > 0
                and all(report[k] == 0 for k in ("failed", "recovery_copy_failed", "original_preservation_failed"))
                and lines.index("private settings-only actual Settings Center DialogShown")
                < applied[0][0] < saves[0][0]
                < lines.index("private settings-only original modal owner drained after Command"),
                "original successful save report missing or out of order")
    manifest = decode_json(read_bounded(directory / "run-manifest.json"))
    require(type(manifest.get("selected_rate")) is int and type(manifest.get("selected_volume")) is int
            and manifest["selected_rate"] == before["rate"]
            and manifest["selected_volume"] == before["volume"]
            and not manifest.get("restart_saved_profile_sha256"),
            "initial custom-profile receipt missing")
    saved, initial = saved_and_initial(directory)
    require(read_profile(initial) == before and read_profile(saved) == after and saved != initial,
            "saved private settings do not match independent before/after profiles")
    return saved, {"persisted_private_profile": "passed",
                   "saved_profile_sha256": hashlib.sha256(saved).hexdigest(),
                   "restart": "not-yet-established"}


def verify_restart(previous, restarted, source, exe, ui, before, after, expected_saved_hash, foreground_test=None, settings_only=False):
    require(previous.resolve() != restarted.resolve(), "distinct original test directories required")
    saved, result = verify_saved(previous, source, exe, ui, before, after, foreground_test, settings_only)
    require(re.fullmatch(r"[a-fA-F0-9]{64}", expected_saved_hash or "") is not None
            and expected_saved_hash.lower() == result["saved_profile_sha256"],
            "independently reviewed persisted digest mismatch")
    case = "settings-only" if settings_only else "preview"
    second = verify_run(restarted, source, exe, after, ui, foreground_test, case)
    require(second["case"] == case, "new private modal restart required")
    if settings_only:
        require(not any(line.startswith(("private_settings_applied_profile_json ",
                                         "private_settings_save_result_json "))
                        for line in read_bounded(restarted / "stderr.txt").splitlines()),
                "settings-only restart must not apply or save a new profile")
    manifest = decode_json(read_bounded(restarted / "run-manifest.json"))
    require(type(manifest.get("selected_rate")) is int and type(manifest.get("selected_volume")) is int
            and manifest["selected_rate"] == after["rate"]
            and manifest["selected_volume"] == after["volume"]
            and isinstance(manifest.get("restart_saved_profile_sha256"), str)
            and manifest["restart_saved_profile_sha256"].lower() == expected_saved_hash.lower(),
            "exact original saved profile not requested at restart")
    new_saved, new_initial = saved_and_initial(restarted)
    require(new_initial == saved and new_saved == saved and read_profile(new_initial) == after,
            "restart must load exact saved bytes and leave them unchanged")
    one = decode_json(read_bounded(previous / "launch-receipt.json"))
    two = decode_json(read_bounded(restarted / "launch-receipt.json"))
    require((one["pid"], one["creation_utc"]) != (two["pid"], two["creation_utc"]),
            "restart did not have a distinct original process identity")
    return {**result, "restart": "passed", "selected_native_profile_readback": "passed",
            "acoustic": "not-established-by-receipts",
            "physical_input": "not-established-by-receipts",
            "coexistence": "not-established-by-receipts"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--restarted", type=Path)
    parser.add_argument("--expected-source", required=True)
    parser.add_argument("--expected-exe", required=True)
    parser.add_argument("--expected-ui", required=True)
    parser.add_argument("--before-voice", required=True)
    parser.add_argument("--before-rate", type=int, required=True)
    parser.add_argument("--before-volume", type=int, required=True)
    parser.add_argument("--after-voice", required=True)
    parser.add_argument("--after-rate", type=int, required=True)
    parser.add_argument("--after-volume", type=int, required=True)
    parser.add_argument("--settings-only", action="store_true")
    parser.add_argument("--expected-saved-hash")
    parser.add_argument("--expected-foreground-test")
    args = parser.parse_args()
    try:
        before = profile(args.before_voice, args.before_rate, args.before_volume)
        after = profile(args.after_voice, args.after_rate, args.after_volume)
        if args.restarted:
            result = verify_restart(args.previous, args.restarted, args.expected_source,
                                    args.expected_exe, args.expected_ui, before, after,
                                    args.expected_saved_hash, args.expected_foreground_test, args.settings_only)
        else:
            _, result = verify_saved(args.previous, args.expected_source, args.expected_exe,
                                     args.expected_ui, before, after, args.expected_foreground_test, args.settings_only)
        print(json.dumps(result, sort_keys=True))
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.exit(1, f"private settings persistence refused: {error}\n")


if __name__ == "__main__":
    main()
