"""Strict oracle for the explicit synthetic native-reader transcript.

The expected array must come from the independent fixture/pronunciation
oracle, never from the submitted records. This validates the exact accepted
text and native receipt order, not acoustic output or independent stop.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

PREFIX = "synthetic_speech_json "
PROFILE_PREFIX = "synthetic_selected_profile_json "
ORIGIN_PREFIX = "synthetic_fixture_origin_json "
ANCHOR_PREFIX = "native terminal anchor: "
SOURCE_PARAGRAPHS = ("Alpha e\u0301 document", "Beta native 😀 text", "Gamma final paragraph")
SPOKEN_PARAGRAPHS = ("Alpha e\u0301 document", "Beta native GRINNING FACE text", "Gamma final paragraph")
MAX_LOG_BYTES = 2 * 1024 * 1024
MAX_OPERATIONS = 64
IDENTITY = ("tag", "epoch", "document_epoch", "manager_revision", "stream")
STAGES = ("submitted", "started", "ended", "drained")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def decode_json(text):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate JSON field")
            result[key] = value
        return result
    return json.loads(text, object_pairs_hook=unique)


def verify(log, expected, case="completion", expected_profile=None):
    require(case in ("completion", "interruption"), "unknown test case")
    require(isinstance(expected, list) and 0 < len(expected) <= MAX_OPERATIONS
            and all(isinstance(t, str) and t and len(t.encode("utf-16-le")) <= 1024
                    for t in expected), "independent expected speech array invalid")
    require(len(log.encode("utf-8")) <= MAX_LOG_BYTES, "log exceeds bounded fixture size")
    texts = expected if case == "completion" else expected[:1]
    records = []
    profiles = []
    for line in log.split("\n"):
        if line.startswith(PREFIX):
            require(len(records) < MAX_OPERATIONS * len(STAGES), "extra speech records")
            records.append(decode_json(line[len(PREFIX):]))
        elif line.startswith(PROFILE_PREFIX):
            require(not profiles, "duplicate selected-profile receipt")
            profiles.append(decode_json(line[len(PROFILE_PREFIX):]))
    if expected_profile is not None:
        require(isinstance(expected_profile, dict)
                and set(expected_profile) == {"voice_id", "rate", "volume"}
                and isinstance(expected_profile["voice_id"], str)
                and bool(expected_profile["voice_id"])
                and type(expected_profile["rate"]) is int
                and -10 <= expected_profile["rate"] <= 10
                and type(expected_profile["volume"]) is int
                and 0 <= expected_profile["volume"] <= 100,
                "independent expected profile invalid")
        require(len(profiles) == 1 and isinstance(profiles[0], dict)
                and set(profiles[0]) == set(expected_profile)
                and type(profiles[0]["rate"]) is int
                and type(profiles[0]["volume"]) is int
                and profiles[0] == expected_profile,
                "observed selected profile mismatch or missing")
    require(len(records) == len(texts) * len(STAGES), "missing or extra speech receipts")
    tags = set()
    for index, text in enumerate(texts):
        original = None
        for offset, stage in enumerate(STAGES):
            record = records[index * len(STAGES) + offset]
            required = set(IDENTITY) | {"stage"}
            if stage == "submitted":
                required.add("text")
            elif stage == "drained":
                required.add("outcome")
            require(isinstance(record, dict) and set(record) == required,
                    f"operation {index}: unexpected receipt fields")
            require(record["stage"] == stage, f"operation {index}: receipt order mismatch")
            require(all(type(record[k]) is int and record[k] >= 0 for k in IDENTITY)
                    and record["tag"] > 0 and record["stream"] > 0
                    and record["manager_revision"] > 0,
                    f"operation {index}: invalid original identity")
            identity = tuple(record[k] for k in IDENTITY)
            if stage == "submitted":
                require(record["tag"] not in tags, f"operation {index}: repeated original tag")
                tags.add(record["tag"])
                original = identity
                require(record["text"] == text, f"operation {index}: submitted text mismatch")
            else:
                require(identity == original, f"operation {index}: foreign native receipt")
            if stage == "drained":
                outcome = "completed" if case == "completion" else "cancelled"
                require(record["outcome"] == outcome,
                        f"operation {index}: native drain outcome mismatch")
    return {"case": case, "operations": len(texts), "receipts": len(records),
            "transcript": "passed",
            "selected_profile": "passed" if expected_profile is not None else "not-checked",
            "acoustic": "not-established-by-transcript"}



def fixture_expectation(log, launch_pid):
    """Independent golden oracle for this particular immutable document.

    Only the nonce and PID vary. Their source is the separately emitted
    fixture identity, bound to the verified original launch PID. The
    pronunciation rules below deliberately cover only this fixed grammar.
    """
    require(type(launch_pid) is int and 0 < launch_pid <= 0xffffffff,
            "invalid original launch PID")
    origins = [decode_json(line[len(ORIGIN_PREFIX):]) for line in log.split("\n")
               if line.startswith(ORIGIN_PREFIX)]
    require(len(origins) == 1 and isinstance(origins[0], dict)
            and set(origins[0]) == {"title", "pid"}
            and type(origins[0]["pid"]) is int and origins[0]["pid"] == launch_pid
            and isinstance(origins[0]["title"], str), "fixture origin missing or mismatched")
    title = origins[0]["title"]
    match = re.fullmatch(r"AllAloud-IA2-fixture-([1-9][0-9]{0,9})-([1-9][0-9]{0,38})", title)
    require(match is not None and int(match.group(1)) == launch_pid,
            "fixture title outside original generated grammar")
    pid, nonce = match.groups()
    spoken_title = ("All Aloud dash IA 2 dash fixture dash "
                    + " ".join(pid) + " dash " + " ".join(nonce))
    offsets = [0]
    for source in (title, *SOURCE_PARAGRAPHS[:-1]):
        offsets.append(offsets[-1] + len(source.encode("utf-8")) + 1)
    return [spoken_title, *SPOKEN_PARAGRAPHS], offsets


def read_bounded(path):
    require(path.is_file() and path.stat().st_size <= MAX_LOG_BYTES,
            "missing or oversized evidence file")
    return path.read_text(encoding="utf-8-sig")


def verify_run(directory, expected_source, expected_exe, expected_profile=None, expected_ui=None, expected_foreground_test=None, expected_case=None):
    """Verify captured receipts; not a substitute for native stop or hearing."""
    require(re.fullmatch(r"[a-f0-9]{40}", expected_source or "") is not None
            and re.fullmatch(r"[a-fA-F0-9]{64}", expected_exe or "") is not None,
            "independently approved source and executable digest required")
    manifest = decode_json(read_bounded(directory / "run-manifest.json"))
    intent = decode_json(read_bounded(directory / "launch-intent.json"))
    preflight = decode_json(read_bounded(directory / "observer-preflight.json"))
    launch = decode_json(read_bounded(directory / "launch-receipt.json"))
    ready = decode_json(read_bounded(directory / "observer-ready.json"))
    finish = decode_json(read_bounded(directory / "observer-finish.json"))
    require(all(isinstance(item, dict) for item in
                (manifest, intent, preflight, launch, ready, finish)),
            "malformed run receipts")
    require(manifest.get("source") == expected_source
            and isinstance(manifest.get("executable_sha256"), str)
            and manifest["executable_sha256"].lower() == expected_exe.lower()
            and manifest.get("native_protocol") == "passed-process-pending-independent-review"
            and manifest.get("log_drain") == "passed"
            and manifest.get("independent_observer") == "original-exit-observed"
            and bool(manifest.get("supervisor_release_utc"))
            and type(manifest.get("exit_code")) is int and manifest["exit_code"] == 0,
            "original sealed run did not complete")
    # Historical seals carry their own historical verifier. This successor
    # requires the new contract; deleting fields cannot waive containment.
    require(manifest.get("private_job_contract") == "v1"
            and manifest.get("job_containment") == "assigned-before-release"
            and type(manifest.get("job_active_before_release")) is int
            and manifest["job_active_before_release"] == 1
            and type(manifest.get("job_active_after_reader_exit")) is int
            and manifest["job_active_after_reader_exit"] == 0
            and manifest.get("job_drain") == "observed-empty"
            and not manifest.get("job_emergency_retirement"),
            "original private job drain missing or forced")
    require(manifest.get("observer_preflight") == "passed"
            and all(type(manifest.get(key)) is int and 0 <= manifest[key] < bound
                    for key, bound in (("observer_preflight_elapsed_ms", 30000),
                                       ("child_readiness_elapsed_ms", 15000)))
            and preflight.get("retained_launcher_handle") is True
            and bool(intent.get("slot_start_utc"))
            and intent.get("source") == preflight.get("source") == expected_source,
            "independent observer preflight absent or outside original bounds")
    for key in ("launcher_pid", "launcher_creation_utc", "launcher_session",
                "image_path", "exe_sha256"):
        require(intent.get(key) is not None
                and intent[key] == preflight.get(key) == launch.get(key),
                "preflight original launcher/artifact identity mismatch: " + key)
    require(isinstance(manifest.get("observer_sha256"), str)
            and re.fullmatch(r"[a-fA-F0-9]{64}", manifest["observer_sha256"]) is not None
            and manifest["observer_sha256"] == intent.get("observer_sha256")
                == preflight.get("observer_sha256")
            and preflight.get("observer_pid") == ready.get("observer_pid")
            and bool(preflight.get("observer_creation_utc"))
            and preflight.get("observer_creation_utc") == ready.get("observer_creation_utc"),
            "preflight original observer identity mismatch")
    require(isinstance(launch.get("exe_sha256"), str)
            and launch["exe_sha256"].lower() == expected_exe.lower(),
            "original launched executable mismatch")
    for key in ("pid", "creation_utc", "image_path", "exe_sha256"):
        require(launch.get(key) is not None and launch[key] == ready.get(key) == finish.get(key),
                "original child observer identity mismatch: " + key)
    for key in ("launcher_pid", "launcher_creation_utc", "launcher_session"):
        require(launch.get(key) is not None and launch[key] == ready.get(key),
                "original launcher observer identity mismatch: " + key)
    require(ready.get("retained_original_handle") is True
            and type(ready.get("observer_pid")) is int and ready["observer_pid"] > 0
            and ready["observer_pid"] not in (launch.get("pid"), launch.get("launcher_pid"))
            and ready["observer_pid"] == finish.get("observer_pid")
            and bool(ready.get("observer_creation_utc"))
            and finish.get("status") == "observed-original-exit"
            and finish.get("forced") is False
            and type(finish.get("exit_code")) is int and finish["exit_code"] == 0,
            "independent original exit evidence absent or forced")
    require(manifest.get("fixture_scratch_cleanup") in ("empty", "sqlite-family-retired"),
            "private scratch retirement receipt missing")
    for name in ("fixture-temp", "observer-temp"):
        scratch = directory / name
        require(scratch.is_dir() and not any(scratch.iterdir()),
                "private fixture cleanup not established: " + name)
    log = read_bounded(directory / "stderr.txt")
    read_bounded(directory / "stdout.txt")
    case = manifest.get("case")
    require(case in ("completion", "interruption", "preview", "settings-only")
            and intent.get("case") == case
            and (expected_case is None or case == expected_case)
            and (case != "settings-only" or expected_case == "settings-only"),
            "sealed case mismatch or settings-only not independently requested")
    settings_only = case == "settings-only"
    if settings_only:
        require(isinstance(expected_profile, dict)
                and set(expected_profile) == {"voice_id", "rate", "volume"}
                and isinstance(expected_profile["voice_id"], str) and bool(expected_profile["voice_id"])
                and type(expected_profile["rate"]) is int and -10 <= expected_profile["rate"] <= 10
                and type(expected_profile["volume"]) is int and 0 <= expected_profile["volume"] <= 100
                and all(key in manifest and key in intent for key in
                        ("selected_natural_voice", "selected_rate", "selected_volume", "restart_saved_profile_sha256"))
                and manifest.get("settings_only_qualification") ==
                intent.get("settings_only_qualification") == "supervised-modal-v1",
                "explicit settings-only contract and profile required")
        require(not any(line.startswith((PREFIX, PROFILE_PREFIX, ORIGIN_PREFIX, ANCHOR_PREFIX,
                                         "private preview ")) for line in log.splitlines()),
                "settings-only cannot contain integrated reading receipts")
        expected, offsets = [], []
    else:
        expected, offsets = fixture_expectation(log, launch.get("pid"))
    if expected_profile is not None:
        require(manifest.get("selected_natural_voice") == expected_profile.get("voice_id"),
                "requested sealed voice mismatch")
        if any(key in manifest or key in intent for key in ("selected_rate", "selected_volume")):
            require(intent.get("selected_natural_voice") == expected_profile["voice_id"]
                    and all(type(manifest.get(key)) is int
                            and type(intent.get(key)) is int
                            and manifest[key] == intent[key] == expected_profile[field]
                            for key, field in (("selected_rate", "rate"), ("selected_volume", "volume"))),
                    "requested sealed rate/volume mismatch")
            require(manifest.get("restart_saved_profile_sha256") == intent.get("restart_saved_profile_sha256"),
                    "requested private restart digest mismatch")
        else:
            require(expected_profile.get("rate") == 0 and expected_profile.get("volume") == 100,
                    "earlier wrapper cannot qualify custom rate/volume")
    else:
        require(not manifest.get("selected_natural_voice")
                and not any(line.startswith(PROFILE_PREFIX) for line in log.split("\n")),
                "selected-profile run requires independent expected voice")
    if settings_only:
        lines = log.splitlines()
        initial_prefix = "private_settings_initial_profile_json "
        initial = [decode_json(line[len(initial_prefix):]) for line in lines
                   if line.startswith(initial_prefix)]
        require(len(initial) == 1 and isinstance(initial[0], dict)
                and set(initial[0]) == {"voice_id", "rate", "volume"}
                and type(initial[0]["rate"]) is int and type(initial[0]["volume"]) is int
                and initial[0] == expected_profile, "settings-only original native readback mismatch")
        result = {"selected_profile": "passed", "transcript": "not-applicable-settings-only",
                  "operations": 0, "receipts": 0, "acoustic": "not-established-by-receipts"}
    else:
        result = verify(log, expected, "completion" if case == "preview" else case, expected_profile)
    result["case"] = case
    foreground_hash = manifest.get("guest_foreground_sha256")
    if expected_foreground_test is not None:
        require(re.fullmatch(r"[a-fA-F0-9]{64}", expected_foreground_test) is not None
                and re.fullmatch(r"[a-fA-F0-9]{64}", expected_ui or "") is not None
                and re.fullmatch(r"[a-fA-F0-9]{64}", foreground_hash or "") is not None
                and foreground_hash == intent.get("guest_foreground_sha256")
                and all(isinstance(v, str) and v.lower() == expected_foreground_test.lower()
                        for v in (manifest.get("guest_foreground_test_sha256"), intent.get("guest_foreground_test_sha256"))),
                "independent fresh guest foreground identity missing")
        receipt_path = directory / "guest-foreground.json"
        require(receipt_path.is_file() and not receipt_path.is_symlink()
                and 0 < receipt_path.stat().st_size <= 16384, "fresh guest foreground receipt absent")
        raw = receipt_path.read_bytes()
        require(hashlib.sha256(raw).hexdigest() == foreground_hash.lower(), "guest foreground receipt digest mismatch")
        guest = decode_json(raw.decode("utf-8-sig"))
        require(isinstance(guest, dict) and guest.get("source") == expected_source
                and guest.get("architecture") == "arm64" and guest.get("session") == launch.get("launcher_session")
                and type(guest.get("pid")) is int and guest["pid"] > 0 and bool(guest.get("creation_utc"))
                and all(isinstance(v, str) and v.lower() == expected_ui.lower()
                        for v in (guest.get("ui_executable_sha256"), manifest.get("ui_executable_sha256"), intent.get("ui_executable_sha256")))
                and isinstance(guest.get("test_sha256"), str) and guest["test_sha256"].lower() == expected_foreground_test.lower()
                and all(guest.get(k) is True for k in ("shown", "clean_exit", "stdout_eof", "stderr_eof"))
                and guest.get("forced") is False and type(guest.get("exit_code")) is int and guest["exit_code"] == 0,
                "actual fresh guest foreground and clean exit not established")
        if settings_only:
            require(guest.get("identity_check") == "retained-original-handle-image-verified",
                    "settings-only guest retained helper identity missing")
        result["guest_foreground"] = "passed"
    else:
        require(not foreground_hash and not intent.get("guest_foreground_sha256")
                and not manifest.get("guest_foreground_test_sha256")
                and not intent.get("guest_foreground_test_sha256"),
                "pending guest run requires independently approved foreground test digest")
    if case in ("preview", "settings-only"):
        require(expected_profile is not None
                and re.fullmatch(r"[a-fA-F0-9]{64}", expected_ui or "") is not None,
                "independently approved UI and selected voice required")
        require(manifest.get("ui_cleanup") == "original-clean-exit-observed"
                and all(isinstance(value, str) and value.lower() == expected_ui.lower()
                        for value in (manifest.get("ui_executable_sha256"),
                                      intent.get("ui_executable_sha256"),
                                      finish.get("ui_executable_sha256"))),
                "original UI artifact or cleanup mismatch")
        ui = decode_json(read_bounded(directory / "ui-launch.json"))
        ui_ready = decode_json(read_bounded(directory / "ui-ready.json"))
        require(isinstance(ui, dict) and isinstance(ui_ready, dict)
                and set(ui) == {"pid", "reader_pid", "creation_filetime"}
                and set(ui_ready) == set(ui) | {"retained_original_handle"}
                and all(ui[key] == ui_ready[key] for key in ui)
                and type(ui["pid"]) is int and ui["pid"] > 0
                and ui["pid"] not in (launch["pid"], launch["launcher_pid"], ready["observer_pid"])
                and ui["reader_pid"] == launch["pid"]
                and isinstance(ui["creation_filetime"], str)
                and re.fullmatch(r"[1-9][0-9]{0,19}", ui["creation_filetime"]) is not None
                and ui_ready["retained_original_handle"] is True
                and finish.get("ui_pid") == ui["pid"]
                and finish.get("ui_creation_filetime") == ui["creation_filetime"]
                and finish.get("ui_forced") is False
                and type(finish.get("ui_exit_code")) is int and finish["ui_exit_code"] == 0,
                "independent original helper receipt mismatch")
        if settings_only:
            modal = decode_json(read_bounded(directory / "settings-modal-ready.json"))
            require(isinstance(modal, dict) and set(modal) == {
                "reader_pid", "reader_creation_utc", "observer_pid", "ui_pid",
                "ui_creation_filetime", "slot_start_utc", "slot_elapsed_ms", "deadline_slot_ms"
            } and modal["reader_pid"] == launch["pid"]
                and modal["reader_creation_utc"] == launch["creation_utc"]
                and modal["observer_pid"] == ready["observer_pid"]
                and modal["ui_pid"] == ui["pid"]
                and modal["ui_creation_filetime"] == ui["creation_filetime"]
                and modal["slot_start_utc"] == intent["slot_start_utc"]
                and type(modal["slot_elapsed_ms"]) is int
                and 0 <= modal["slot_elapsed_ms"] < 90000
                and type(modal["deadline_slot_ms"]) is int
                and modal["deadline_slot_ms"] == modal["slot_elapsed_ms"] + 300000
                and modal["deadline_slot_ms"] <= 390000
                and manifest.get("modal_slot_elapsed_ms") == finish.get("modal_slot_elapsed_ms") == modal["slot_elapsed_ms"]
                and manifest.get("modal_deadline_slot_ms") == finish.get("modal_deadline_slot_ms") == modal["deadline_slot_ms"]
                and type(finish.get("modal_exit_slot_ms")) is int
                and manifest.get("modal_exit_slot_ms") == finish["modal_exit_slot_ms"]
                and modal["slot_elapsed_ms"] <= finish["modal_exit_slot_ms"] <= modal["deadline_slot_ms"],
                "original bounded settings-only modal receipt mismatch")
            markers = (
                "private settings-only actual Settings Center DialogShown",
                "private settings-only original modal owner drained after Command",
            )
            require(markers[0] in lines and
                    next(i for i, line in enumerate(lines) if line.startswith(initial_prefix))
                    < lines.index(markers[0]),
                    "original selected profile must precede modal opening")
        else:
            markers = (
                "private preview original reading owner released; original selected manager retained",
                "private preview original document/browser released and selected endpoint ready",
                "private preview actual Settings Center DialogShown terminal",
                "private preview original selected modal owner drained; no ordinary input rearm",
            )
        lines = log.split("\n")
        require(all(lines.count(marker) == 1 for marker in markers)
                and [lines.index(marker) for marker in markers]
                    == sorted(lines.index(marker) for marker in markers),
                "original modal transition receipt absent or out of order")
        if settings_only:
            result["settings_only_modal"] = "passed"
            result["modal_deadline_slot_ms"] = modal["deadline_slot_ms"]
        else:
            result["private_modal_transition"] = "passed"
        result["ui_cleanup"] = "passed"
        result["settings_apply_and_restart"] = "not-established-by-transition"
    else:
        require((expected_ui is None or expected_foreground_test is not None) and not manifest.get("ui_cleanup"),
                "unexpected modal evidence in reader-only test")
    anchors = []
    for line in log.split("\n"):
        if line.startswith(ANCHOR_PREFIX):
            anchor = re.fullmatch(r"native terminal anchor: line=([0-9]+) utf8=([0-9]+)", line)
            require(anchor is not None, "malformed terminal anchor")
            anchors.append(tuple(map(int, anchor.groups())))
    required_anchors = list(enumerate(offsets)) if case != "interruption" else []
    require(anchors == required_anchors, "missing, extra or incorrect terminal anchors")
    return {**result, "fixture_origin": "not-applicable-settings-only" if settings_only else "passed", "terminal_anchors": len(anchors),
            "sealed_run_receipts": "passed", "native_cleanup_receipts": "passed",
            "physical_input": "not-established-by-receipts",
            "coexistence": "not-established-by-receipts"}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", type=Path)
    parser.add_argument("--run-directory", type=Path, help="sealed reader evidence directory")
    parser.add_argument("--expected-run-case", choices=("completion", "interruption", "preview", "settings-only"))
    parser.add_argument("--expected-source")
    parser.add_argument("--expected-exe")
    parser.add_argument("--expected-ui", help="independently approved UI helper SHA256")
    parser.add_argument("--expected-foreground-test", help="independently approved fresh guest foreground diagnostic SHA256")
    parser.add_argument("--expected", type=Path,
                        help="independent JSON array of exact expected native input strings")
    parser.add_argument("--case", choices=("completion", "interruption"), default="completion")
    parser.add_argument("--expected-voice", help="independently selected exact installed token")
    parser.add_argument("--expected-rate", type=int, default=0)
    parser.add_argument("--expected-volume", type=int, default=100)
    args = parser.parse_args()
    try:
        profile = ({"voice_id": args.expected_voice, "rate": args.expected_rate,
                    "volume": args.expected_volume} if args.expected_voice else None)
        if args.run_directory:
            require(args.log is None and args.expected is None,
                    "sealed run and raw transcript modes are mutually exclusive")
            result = verify_run(args.run_directory, args.expected_source, args.expected_exe, profile, args.expected_ui, args.expected_foreground_test, args.expected_run_case)
        else:
            require(args.log is not None and args.expected is not None,
                    "raw mode needs both log and independent expected array")
            result = verify(read_bounded(args.log), decode_json(read_bounded(args.expected)),
                            args.case, profile)
        print(json.dumps(result, sort_keys=True))
    except (OSError, ValueError) as error:
        parser.exit(1, f"native speech transcript refused: {error}\n")


if __name__ == "__main__":
    main()
