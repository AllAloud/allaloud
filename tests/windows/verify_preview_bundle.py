"""Offline integrity and qualification check for an exact Windows preview zip.

This review utility never extracts or executes an archive. Supply the source,
architecture, Actions run and archive digest independently of its contents.
A passing result qualifies only the hosted package, not native reader execution,
physical input, acoustic output, profile persistence or coexistence.
"""
import argparse
import hashlib
import io
import json
import re
import stat
import struct
import subprocess
import zipfile
from pathlib import Path

from verify_native_speech_transcript import decode_json, require

MAX_ARCHIVE = 64 * 1024 * 1024
MAX_MEMBER = 32 * 1024 * 1024
MAX_TOTAL = 128 * 1024 * 1024
ARCH = {"x64": ("x86_64-pc-windows-msvc", 0x8664),
        "arm64": ("aarch64-pc-windows-msvc", 0xaa64)}
BOUND = {
    "executable_sha256": "okur.exe",
    "ui_executable_sha256": "okur-ui.exe",
    "runner_sha256": "run-prebuilt-native-reading.ps1",
    "observer_sha256": "observe-native-reading.ps1",
    "evidence_verifier_sha256": "verify_native_speech_transcript.py",
    "native_preview_custody_receipt_sha256": "native-preview-custody.txt",
    "wrapper_receipt_sha256": "ps51-receipt.json",
    "native_ui_dialog_receipt_sha256": "native-ui-dialog.json",
    "native_dialog_foreground_receipt_sha256": "native-dialog-foreground.txt",
    "browser_receipt_sha256": "edge-native-document.txt",
    "startup_receipt_sha256": "native-startup-finalization.txt",
    "shared_compatibility_receipt_sha256": "shared-compatibility.txt",
    "foreground_receipt_sha256": "foreground-preflight.txt",
    "sapi_fresh_queue_receipt_sha256": "sapi-fresh-queue.txt",
    "sapi_fresh_queue_native_receipt_sha256": "sapi-fresh-queue-native.txt",
}
CONTROLS = {
    "original_context_renewal_": 3,
    "native_reading_supervisor_requires_complete_exact_closed_pipe": 1,
    "natural_default_": 2,
    "native_profile_owner_": 4,
    "fixture_browser_auxiliary_temp_is_private_and_removed": 1,
    "sapi_synthetic_transcript_disabled_by_default_and_exact_unicode": 1,
    "synthetic_fixture_golden_pronunciation_is_exact": 1,
    "native_preview_modal_handoff_does_not_claim_readiness_from_request": 1,
}
CASES = {
    "completion": "passed-process-pending-independent-review",
    "selected-natural": "passed-process-pending-independent-review",
    "preview-helper": "passed-process-pending-independent-review",
    "wrong-ui-digest": "prelaunch-refused",
    "interruption": "passed-process-pending-independent-review",
    "nonzero": "failed-or-blocked",
    "residual": "fixture-cleanup-unestablished",
    "wrong-digest": "prelaunch-refused",
    "wrong-architecture": "prelaunch-refused",
    "unauthorized": "prelaunch-refused",
    "deadline": "deadline-unestablished-drain",
    "wrong-observer-digest": "prelaunch-refused",
    "observer-preflight-refusal": "observer-preflight-unestablished",
    "observer-refusal": "observer-readiness-unestablished",
}


RESTART_CASES = {
    "selected-custom": "passed-process-pending-independent-review",
    "preview-restart": "passed-process-pending-independent-review",
    "wrong-restart-digest": "prelaunch-refused",
    "profile-without-voice": "prelaunch-refused",
    "invalid-rate": "prelaunch-refused",
    "invalid-volume": "prelaunch-refused",
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def valid_hash(value):
    return isinstance(value, str) and re.fullmatch(r"[a-fA-F0-9]{64}", value) is not None


def match_hash(data, expected, label):
    require(valid_hash(expected) and digest(data) == expected.lower(),
            "digest mismatch: " + label)


def pe_machine(data, name, machine):
    require(len(data) >= 64 and data[:2] == b"MZ", "invalid native MZ: " + name)
    offset = struct.unpack_from("<I", data, 60)[0]
    require(64 <= offset <= len(data) - 6 and data[offset:offset+4] == b"PE\0\0"
            and struct.unpack_from("<H", data, offset + 4)[0] == machine,
            "native PE machine mismatch: " + name)


def verify_source(repository, manifest, archive):
    """Compare manifest-bound source files against the independently pinned Git tree."""
    def blob(path):
        require(re.fullmatch(r"[A-Za-z0-9_./-]+", path) is not None
                and not any(part in ("", ".", "..") for part in path.split("/")),
                "invalid fixture source path")
        result = subprocess.run(
            ["git", "-C", str(repository), "show", manifest["source"] + ":" + path],
            check=True, capture_output=True, timeout=10,
        )
        return result.stdout
    match_hash(blob("Cargo.lock"), manifest["cargo_lock_sha256"], "source Cargo.lock")
    for path, value in manifest["fixture_source_sha256"].items():
        match_hash(blob(path), value, "source " + path)
    qualification = "openspec/changes/stabilize-windows-baseline/qualification/"
    for name in ("run-prebuilt-native-reading.ps1", "observe-native-reading.ps1",
                 "windows-prebuilt-native-reading.md"):
        require(blob(qualification + name) == archive.read(name), "archive/source mismatch: " + name)
    if manifest.get("foreground_qualification") == "guest-required-v1":
        require(blob(qualification + "test-native-ui-dialog.ps1") == archive.read("test-native-ui-dialog.ps1"),
                "pending diagnostic script/source mismatch")
    require(blob("tests/windows/verify_native_speech_transcript.py") ==
            archive.read("verify_native_speech_transcript.py"), "archive/source transcript verifier mismatch")
    if manifest.get("settings_controls_contract") == "private-profile-controls-v1":
        require(blob("tests/windows/verify_native_profile_restart.py") ==
                archive.read("verify_native_profile_restart.py"), "archive/source profile verifier mismatch")


def verify_archive(path, expected_source, expected_arch, expected_run, expected_digest,
                   repository=None, pending_guest=False):
    require(re.fullmatch(r"[a-f0-9]{40}", expected_source or "") is not None
            and expected_arch in ARCH and re.fullmatch(r"[1-9][0-9]*", expected_run or "") is not None,
            "independent source, architecture and Actions run required")
    require(path.is_file() and 0 < path.stat().st_size <= MAX_ARCHIVE, "archive absent or oversized")
    data = path.read_bytes()
    match_hash(data, expected_digest, "archive")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        infos = archive.infolist()
        names = [i.filename for i in infos]
        require(len(names) == len(set(n.casefold() for n in names)) <= 64
                and all(re.fullmatch(r"[A-Za-z0-9_.-]+", n) and n not in (".", "..") for n in names)
                and all(not i.is_dir() and not stat.S_ISLNK(i.external_attr >> 16)
                        and 0 < i.file_size <= MAX_MEMBER for i in infos)
                and sum(i.file_size for i in infos) <= MAX_TOTAL,
                "unexpected archive paths, duplicate names or sizes")
        require("build-manifest.json" in names, "manifest missing")
        manifest = decode_json(archive.read("build-manifest.json").decode("utf-8-sig"))
        require(isinstance(manifest, dict), "manifest malformed")
        target, machine = ARCH[expected_arch]
        require(manifest.get("source") == expected_source and manifest.get("architecture") == expected_arch
                and manifest.get("target") == target and manifest.get("pe_machine") == machine
                and str(manifest.get("github_run_id")) == expected_run,
                "manifest source/run/architecture mismatch")
        for key, value in {
            "build": "passed", "source_gates": "passed", "browser": "edge",
            "browser_native_tests": "passed", "native_execution": "not-run",
            "acoustic": "not-tested", "physical_input": "not-tested",
            "lock_audit": "passed-required-exact-workflow-job",
            "wrapper_qualification": "native PS5.1 supervised benign child and native idle UI helper; actual reader gate refusal only",
        }.items():
            require(manifest.get(key) == value, "manifest qualification mismatch: " + key)
        require(valid_hash(manifest.get("cargo_lock_sha256")), "Cargo.lock digest absent")
        fixture = manifest.get("fixture_source_sha256")
        require(isinstance(fixture, dict) and len(fixture) >= 15
                and all(isinstance(k, str) and k.startswith("crates/") and valid_hash(v)
                        for k, v in fixture.items()), "fixture source digest inventory absent")
        controls = manifest.get("new_control_receipt_sha256")
        require(isinstance(controls, dict) and set(controls) == set(CONTROLS),
                "exact control receipt inventory mismatch")
        # The new delayed-foreground regression is required for successors.
        # Older complete seals are inspectable without this new member.
        bound = dict(BOUND)
        controls_contract = manifest.get("settings_controls_contract")
        require(controls_contract in (None, "private-profile-controls-v1"), "unknown private controls contract")
        if controls_contract == "private-profile-controls-v1":
            require(manifest.get("settings_only_qualification") == "supervised-modal-v1"
                    and all(path in fixture for path in (
                        "crates/okur-core/src/engine.rs",
                        "crates/okur-core/src/engine/selected_profile.rs",
                        "crates/okur-core/src/ui/settings_tree.rs",
                    )), "private controls source inventory incomplete")
            bound["profile_verifier_sha256"] = "verify_native_profile_restart.py"
        else:
            require("profile_verifier_sha256" not in manifest, "unbound profile verifier")
        if "native_dialog_foreground_receipt_sha256" not in manifest:
            require("crates/okur-ui/src/dialog.rs" not in fixture,
                    "new dialog qualification receipt missing")
            del bound["native_dialog_foreground_receipt_sha256"]
        pending = manifest.get("foreground_qualification") == "guest-required-v1"
        require(pending == pending_guest and manifest.get("foreground_qualification") in (None, "guest-required-v1"),
                "pending build must be reviewed explicitly, not as a qualified hosted package")
        if pending:
            require(expected_arch == "arm64" and manifest.get("foreground_gate_controls") == "v1"
                    and manifest.get("profile_restart_parameters") == "exact-private-restart-v1",
                    "pending build requires all current controls")
            bound["foreground_test_sha256"] = "test-native-ui-dialog.ps1"
        members = set(bound.values()) | {k + ".txt" for k in controls} | {
            "build-manifest.json", "windows-prebuilt-native-reading.md"
        }
        require(set(names) == members, "exact archive member inventory mismatch")
        for key, name in bound.items():
            match_hash(archive.read(name), manifest.get(key), name)
        for selector, count in CONTROLS.items():
            name = selector + ".txt"
            receipt = archive.read(name)
            match_hash(receipt, controls[selector], name)
            require(f"test result: ok. {count} passed; 0 failed; 0 ignored".encode() in receipt,
                    "exact test control count missing: " + selector)
        for name in ("okur.exe", "okur-ui.exe"):
            pe_machine(archive.read(name), name, machine)
        stack_bound = "crates/okur/build.rs" in fixture
        if stack_bound or "reader_stack_reserve_bytes" in manifest:
            reader = archive.read("okur.exe")
            offset = struct.unpack_from("<I", reader, 60)[0] + 24
            require(stack_bound and len(reader) >= offset + 80
                    and struct.unpack_from("<H", reader, offset)[0] == 0x20b
                    and manifest.get("reader_stack_reserve_bytes") == 8388608
                    and struct.unpack_from("<Q", reader, offset + 72)[0] == 8388608,
                    "private reader main stack reserve mismatch")
        wrapper = decode_json(archive.read("ps51-receipt.json").decode("utf-8-sig"))
        require(wrapper.get("source") == expected_source and wrapper.get("architecture") == expected_arch
                and wrapper.get("browser") == "edge" and wrapper.get("actual_executable_gate_refusal") == "passed"
                and wrapper.get("qualified_runtime_assembly") == "mscorlib"
                and wrapper.get("interactive") is True and wrapper.get("psreadline_version"),
                "original wrapper qualification identity mismatch")
        for key, manifest_key in (("sealed_exe_sha256", "executable_sha256"),
                                  ("runner_sha256", "runner_sha256"),
                                  ("observer_sha256", "observer_sha256")):
            require(valid_hash(wrapper.get(key)) and wrapper[key].lower() == manifest[manifest_key].lower(),
                    "original wrapper seal mismatch: " + key)
        cases = wrapper.get("cases")
        settings_contract = manifest.get("settings_only_qualification")
        require(settings_contract in (None, "supervised-modal-v1"), "unknown settings-only contract")
        restart_version = manifest.get("profile_restart_parameters")
        require(restart_version in (None, "exact-private-restart-v1"), "unknown restart qualification contract")
        required_cases = CASES if restart_version is None else {**CASES, **RESTART_CASES}
        foreground_controls = manifest.get("foreground_gate_controls")
        require(foreground_controls in (None, "v1"), "unknown foreground controls")
        if foreground_controls == "v1":
            required_cases = {**required_cases,
                              "pending-foreground-not-authorized": "prelaunch-refused",
                              "pending-wrong-foreground-test": "prelaunch-refused"}
        job_contract = manifest.get("private_job_containment")
        require(job_contract in (None, "v1"), "unknown private job containment contract")
        if job_contract == "v1":
            require(foreground_controls == "v1" and stack_bound, "private job requires current stack and foreground controls")
            required_cases = {**required_cases, "crash-residual": "fixture-process-drain-unestablished"}
        scratch_contract = manifest.get("private_scratch_retirement")
        require(scratch_contract in (None, "v1"), "unknown private scratch contract")
        if scratch_contract == "v1":
            require(job_contract == "v1", "private scratch requires original job containment")
            required_cases = {**required_cases,
                              "sqlite-scratch": "passed-process-pending-independent-review",
                              "invalid-sqlite-scratch": "fixture-cleanup-unestablished"}
        if settings_contract == "supervised-modal-v1":
            require(scratch_contract == "v1" and restart_version == "exact-private-restart-v1",
                    "settings-only requires full custody and restart contract")
            required_cases = {**required_cases,
                "settings-only": "passed-process-pending-independent-review",
                "settings-only-restart": "passed-process-pending-independent-review",
                "settings-cross-case": "prelaunch-refused",
                "settings-no-voice": "prelaunch-refused",
                "settings-wrong-ui": "prelaunch-refused",
                "settings-no-marker": "failed-or-blocked",
                "settings-pre-modal-deadline": "deadline-unestablished-drain",
                "settings-modal-deadline": "deadline-unestablished-drain",
            }
        require(isinstance(cases, list) and len(cases) == len(required_cases)
                and all(isinstance(c, dict) and c.get("result") == "PASS"
                        and c.get("case") in required_cases and c.get("expected") == required_cases[c["case"]] for c in cases)
                and {c["case"] for c in cases} == set(required_cases), "exact supervised cases missing")
        dialog = decode_json(archive.read("native-ui-dialog.json").decode("utf-8-sig"))
        if pending:
            require(dialog.get("source") == expected_source and dialog.get("architecture") == "arm64"
                    and valid_hash(dialog.get("ui_executable_sha256"))
                    and dialog["ui_executable_sha256"].lower() == manifest["ui_executable_sha256"].lower()
                    and valid_hash(dialog.get("test_sha256"))
                    and dialog["test_sha256"].lower() == manifest["foreground_test_sha256"].lower()
                    and dialog.get("shown") is False and dialog.get("forced") is False
                    and dialog.get("original_window_present_at_failure") is True
                    and type(dialog.get("observed_exit_code")) is int and dialog["observed_exit_code"] == 0
                    and isinstance(dialog.get("helper_diagnostic"), str)
                    and dialog["helper_diagnostic"].strip() == "okur-ui: original dialog foreground confirmation expired",
                    "pending build is not an isolated clean hosted foreground refusal")
            require(repository is not None, "pending build requires independent exact source review")
        else:
            require(all(dialog.get(k) is True for k in ("shown", "clean_exit", "stdout_eof", "stderr_eof"))
                    and dialog.get("forced") is False and type(dialog.get("exit_code")) is int
                    and dialog["exit_code"] == 0, "native helper dialog receipt incomplete")
        if "native_dialog_foreground_receipt_sha256" in bound:
            require(b"test result: ok. 1 passed; 0 failed; 0 ignored" in archive.read("native-dialog-foreground.txt"),
                    "new foreground regression did not execute")
        if repository is not None:
            verify_source(repository, manifest, archive)
        return {
            "source_tree": "verified" if repository is not None else "not-checked",
            "source": expected_source, "architecture": expected_arch, "github_run_id": expected_run,
            "archive_sha256": digest(data), "manifest_sha256": digest(archive.read("build-manifest.json")),
            "verified_members": len(bound) + len(controls), "archive_members": len(names),
            "wrapper_cases": len(cases), "native_dialog": "guest-required" if pending else "passed",
            "hosted_package": "not-qualified-foreground" if pending else "passed",
            "staging_only": pending,
            "native_reader": "not-established-by-package",
            "physical_input": "not-established-by-package",
            "acoustic": "not-established-by-package",
            "settings_apply_and_restart": "not-established-by-package",
            "coexistence": "not-established-by-package",
            "approved_digests": {name: manifest[key].lower() for key, name in bound.items()},
        }


def verify_helper_diagnostic(path, expected_source, expected_arch, expected_run,
                             expected_digest, repository=None):
    """Inspect only a diagnostic helper package; never authorize a reader."""
    require(re.fullmatch(r"[a-f0-9]{40}", expected_source or "") is not None
            and expected_arch in ARCH
            and re.fullmatch(r"[1-9][0-9]*", expected_run or "") is not None,
            "independently approved diagnostic identity required")
    require(path.is_file() and 0 < path.stat().st_size <= MAX_ARCHIVE, "invalid diagnostic archive")
    data = path.read_bytes()
    match_hash(data, expected_digest, "diagnostic archive")
    members = {
        "ui_executable_sha256": "okur-ui.exe",
        "test_sha256": "test-native-ui-dialog.ps1",
        "hosted_dialog_receipt_sha256": "native-ui-dialog.json",
        "foreground_receipt_sha256": "native-dialog-foreground.txt",
    }
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        infos = archive.infolist()
        names = [i.filename for i in infos]
        require(len(names) == 5 and set(names) == set(members.values()) | {"diagnostic-manifest.json"}
                and all(not i.is_dir() and not stat.S_ISLNK(i.external_attr >> 16)
                        and 0 < i.file_size <= MAX_MEMBER for i in infos),
                "helper-only archive inventory mismatch")
        manifest = decode_json(archive.read("diagnostic-manifest.json").decode("utf-8-sig"))
        target, machine = ARCH[expected_arch]
        require(isinstance(manifest, dict) and manifest.get("source") == expected_source
                and manifest.get("architecture") == expected_arch and manifest.get("target") == target
                and manifest.get("pe_machine") == machine
                and str(manifest.get("github_run_id")) == expected_run
                and manifest.get("classification") == "helper-only-diagnostic-not-reader-qualification"
                and manifest.get("source_gates") == "passed"
                and manifest.get("browser_native_tests") == "passed"
                and manifest.get("native_reader") == "not-run"
                and valid_hash(manifest.get("wrapper_receipt_sha256")),
                "diagnostic manifest identity mismatch")
        for key, name in members.items():
            match_hash(archive.read(name), manifest.get(key), name)
        pe_machine(archive.read("okur-ui.exe"), "okur-ui.exe", machine)
        require(b"test result: ok. 1 passed; 0 failed; 0 ignored" in archive.read("native-dialog-foreground.txt"),
                "foreground observation regression absent")
        hosted = decode_json(archive.read("native-ui-dialog.json").decode("utf-8-sig"))
        require(isinstance(hosted, dict) and hosted.get("source") == expected_source
                and hosted.get("architecture") == expected_arch
                and all(valid_hash(hosted.get(k)) and hosted[k].lower() == manifest[k].lower()
                        for k in ("ui_executable_sha256", "test_sha256"))
                and hosted.get("forced") is False
                and type(hosted.get("pid")) is int and hosted["pid"] > 0
                and type(hosted.get("session")) is int and hosted["session"] > 0
                and bool(hosted.get("creation_utc")),
                "hosted diagnostic process identity or clean retirement absent")
        successful = all(hosted.get(k) is True for k in ("shown", "clean_exit", "stdout_eof", "stderr_eof")) and hosted.get("exit_code") == 0
        if not successful:
            require(hosted.get("observed_exit_code") == 0,
                    "original failed helper's clean retirement not established")
        if repository is not None:
            result = subprocess.run(
                ["git", "-C", str(repository), "show", expected_source
                 + ":openspec/changes/stabilize-windows-baseline/qualification/test-native-ui-dialog.ps1"],
                check=True, capture_output=True, timeout=10,
            )
            require(result.stdout == archive.read("test-native-ui-dialog.ps1"),
                    "diagnostic script/source mismatch")
        return {
            "source": expected_source, "architecture": expected_arch, "github_run_id": expected_run,
            "archive_sha256": digest(data), "archive_members": len(names),
            "classification": "helper-only-diagnostic-not-reader-qualification",
            "hosted_foreground": "passed" if successful else "unestablished",
            "source_tree": "verified" if repository is not None else "not-checked",
            "native_reader": "not-authorized-by-diagnostic",
            "approved_digests": {name: manifest[key].lower() for key, name in members.items()},
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--expected-source", required=True)
    parser.add_argument("--expected-architecture", choices=ARCH, required=True)
    parser.add_argument("--expected-run", required=True)
    parser.add_argument("--expected-archive-sha256", required=True)
    parser.add_argument("--source-repository", type=Path, help="locally available exact Git source")
    parser.add_argument("--helper-only", action="store_true", help="review diagnostic archive; no reader authorization")
    parser.add_argument("--pending-guest", action="store_true", help="review staged build only; fresh exact guest foreground test still required")
    args = parser.parse_args()
    try:
        require(not (args.helper_only and args.pending_guest), "choose one review mode")
        verify = verify_helper_diagnostic if args.helper_only else verify_archive
        options = {"pending_guest": args.pending_guest} if not args.helper_only else {}
        print(json.dumps(verify(args.archive, args.expected_source,
                                        args.expected_architecture, args.expected_run,
                                        args.expected_archive_sha256, args.source_repository, **options), sort_keys=True))
    except (OSError, ValueError, KeyError, TypeError, zipfile.BadZipFile, subprocess.SubprocessError) as error:
        parser.exit(1, f"private preview bundle refused: {error}\n")


if __name__ == "__main__":
    main()
