import json
import struct
import unittest
from unittest.mock import patch
import zipfile
from pathlib import Path
from tempfile import TemporaryDirectory

from verify_preview_bundle import ARCH, BOUND, CASES, CONTROLS, RESTART_CASES, digest, verify_archive, verify_helper_diagnostic

SOURCE = "a" * 40
RUN = "12345"


def fixture(arch="arm64"):
    target, machine = ARCH[arch]
    pe = bytearray(70)
    pe[:2] = b"MZ"
    struct.pack_into("<I", pe, 60, 64)
    pe[64:68] = b"PE\0\0"
    struct.pack_into("<H", pe, 68, machine)
    files = {name: b"fixed synthetic receipt" for name in BOUND.values()}
    files.update({"okur.exe": bytes(pe), "okur-ui.exe": bytes(pe)})
    files["windows-prebuilt-native-reading.md"] = b"synthetic documentation"
    files["native-dialog-foreground.txt"] = b"test result: ok. 1 passed; 0 failed; 0 ignored"
    files["native-ui-dialog.json"] = json.dumps({
        "shown": True, "clean_exit": True, "stdout_eof": True,
        "stderr_eof": True, "forced": False, "exit_code": 0,
    }).encode()
    wrapper = {
        "source": SOURCE, "architecture": arch, "browser": "edge",
        "actual_executable_gate_refusal": "passed",
        "qualified_runtime_assembly": "mscorlib", "interactive": True,
        "psreadline_version": "2.0.0",
        "sealed_exe_sha256": digest(files["okur.exe"]),
        "runner_sha256": digest(files["run-prebuilt-native-reading.ps1"]),
        "observer_sha256": digest(files["observe-native-reading.ps1"]),
        "cases": [{"case": name, "result": "PASS", "expected": expected}
                  for name, expected in CASES.items()],
    }
    files["ps51-receipt.json"] = json.dumps(wrapper).encode()
    for name, count in CONTROLS.items():
        files[name + ".txt"] = f"test result: ok. {count} passed; 0 failed; 0 ignored".encode()
    manifest = {
        "source": SOURCE, "architecture": arch, "target": target,
        "pe_machine": machine, "github_run_id": RUN, "build": "passed",
        "source_gates": "passed", "browser": "edge", "browser_native_tests": "passed",
        "native_execution": "not-run", "acoustic": "not-tested", "physical_input": "not-tested",
        "lock_audit": "passed-required-exact-workflow-job",
        "wrapper_qualification": "native PS5.1 supervised benign child and native idle UI helper; actual reader gate refusal only",
        "cargo_lock_sha256": "b" * 64,
        "fixture_source_sha256": {f"crates/example/{n}.rs": "c" * 64 for n in range(15)},
        "new_control_receipt_sha256": {n: digest(files[n + ".txt"]) for n in CONTROLS},
    }
    manifest["fixture_source_sha256"]["crates/okur-ui/src/dialog.rs"] = "d" * 64
    manifest.update({key: digest(files[name]) for key, name in BOUND.items()})
    return files, manifest


def archive(path, files, manifest):
    with zipfile.ZipFile(path, "w") as z:
        for name, data in files.items():
            z.writestr(name, data)
        z.writestr("build-manifest.json", json.dumps(manifest))
    return digest(path.read_bytes())


class BundleTests(unittest.TestCase):
    def test_both_architectures(self):
        for arch in ARCH:
            with self.subTest(arch=arch), TemporaryDirectory() as root:
                path = Path(root) / "bundle.zip"
                files, manifest = fixture(arch)
                sha = archive(path, files, manifest)
                result = verify_archive(path, SOURCE, arch, RUN, sha)
                self.assertEqual(result["wrapper_cases"], 14)
                self.assertEqual(result["native_reader"], "not-established-by-package")

    def test_refuses_unapproved_archive_identity(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "bundle.zip"
            files, manifest = fixture()
            sha = archive(path, files, manifest)
            for source, arch, run, value in (
                ("f" * 40, "arm64", RUN, sha), (SOURCE, "x64", RUN, sha),
                (SOURCE, "arm64", "22222", sha), (SOURCE, "arm64", RUN, "0" * 64),
            ):
                with self.assertRaises(ValueError):
                    verify_archive(path, source, arch, run, value)

    def test_refuses_bad_members_and_unbound_evidence(self):
        for mode in ("path", "case-alias", "extra", "missing", "digest", "machine",
                     "dialog", "wrapper", "foreground", "test-count"):
            with self.subTest(mode=mode), TemporaryDirectory() as root:
                path = Path(root) / "bundle.zip"
                files, manifest = fixture()
                if mode == "path":
                    files["../unexpected"] = b"unapproved"
                elif mode == "case-alias":
                    files["OKUR.EXE"] = files["okur.exe"]
                elif mode == "extra":
                    files["unexpected.exe"] = files["okur.exe"]
                elif mode == "missing":
                    del files["okur-ui.exe"]
                elif mode == "digest":
                    files["okur-ui.exe"] += b"unapproved change"
                elif mode == "machine":
                    wrong = bytearray(files["okur-ui.exe"])
                    struct.pack_into("<H", wrong, 68, ARCH["x64"][1])
                    files["okur-ui.exe"] = bytes(wrong)
                    manifest["ui_executable_sha256"] = digest(files["okur-ui.exe"])
                elif mode == "dialog":
                    receipt = json.loads(files["native-ui-dialog.json"])
                    receipt["forced"] = True
                    files["native-ui-dialog.json"] = json.dumps(receipt).encode()
                    manifest["native_ui_dialog_receipt_sha256"] = digest(files["native-ui-dialog.json"])
                elif mode == "wrapper":
                    receipt = json.loads(files["ps51-receipt.json"])
                    receipt["cases"][-1] = receipt["cases"][0]
                    files["ps51-receipt.json"] = json.dumps(receipt).encode()
                    manifest["wrapper_receipt_sha256"] = digest(files["ps51-receipt.json"])
                elif mode == "foreground":
                    del files["native-dialog-foreground.txt"]
                    del manifest["native_dialog_foreground_receipt_sha256"]
                elif mode == "test-count":
                    selector = "natural_default_"
                    files[selector + ".txt"] = b"test result: ok. 0 passed; 0 failed; 0 ignored"
                    manifest["new_control_receipt_sha256"][selector] = digest(files[selector + ".txt"])
                sha = archive(path, files, manifest)
                with self.assertRaises(ValueError):
                    verify_archive(path, SOURCE, "arm64", RUN, sha)


    def test_private_reader_stack_reserve_matches_pe_and_source_inventory(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "bundle.zip"
            files, manifest = fixture()
            manifest["fixture_source_sha256"]["crates/okur/build.rs"] = "c" * 64
            manifest["reader_stack_reserve_bytes"] = 8388608
            for reserve in (8388608, 1048576):
                pe = bytearray(files["okur.exe"][:70])
                pe.extend(bytes(168 - len(pe)))
                struct.pack_into("<H", pe, 88, 0x20b)
                struct.pack_into("<Q", pe, 160, reserve)
                files["okur.exe"] = bytes(pe)
                manifest["executable_sha256"] = digest(pe)
                wrapper = json.loads(files["ps51-receipt.json"])
                wrapper["sealed_exe_sha256"] = digest(pe)
                files["ps51-receipt.json"] = json.dumps(wrapper).encode()
                manifest["wrapper_receipt_sha256"] = digest(files["ps51-receipt.json"])
                sha = archive(path, files, manifest)
                if reserve == 8388608:
                    verify_archive(path, SOURCE, "arm64", RUN, sha)
                else:
                    with self.assertRaisesRegex(ValueError, "stack reserve mismatch"):
                        verify_archive(path, SOURCE, "arm64", RUN, sha)

    def test_private_job_seal_requires_abrupt_exit_control(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "bundle.zip"
            files, manifest = fixture()
            pe = bytearray(files["okur.exe"])
            pe.extend(bytes(168 - len(pe)))
            struct.pack_into("<H", pe, 88, 0x20b)
            struct.pack_into("<Q", pe, 160, 8388608)
            files["okur.exe"] = bytes(pe)
            manifest["executable_sha256"] = digest(pe)
            manifest["fixture_source_sha256"]["crates/okur/build.rs"] = "c" * 64
            manifest.update(reader_stack_reserve_bytes=8388608, private_job_containment="v1",
                            foreground_gate_controls="v1", profile_restart_parameters="exact-private-restart-v1")
            wrapper = json.loads(files["ps51-receipt.json"])
            wrapper["sealed_exe_sha256"] = digest(pe)
            wrapper["cases"].extend({"case": n, "expected": e, "result": "PASS"}
                                    for n, e in RESTART_CASES.items())
            wrapper["cases"].extend({"case": n, "expected": "prelaunch-refused", "result": "PASS"}
                                    for n in ("pending-foreground-not-authorized", "pending-wrong-foreground-test"))
            def seal():
                files["ps51-receipt.json"] = json.dumps(wrapper).encode()
                manifest["wrapper_receipt_sha256"] = digest(files["ps51-receipt.json"])
                return archive(path, files, manifest)
            with self.assertRaisesRegex(ValueError, "supervised cases"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            wrapper["cases"].append({"case": "crash-residual", "expected": "fixture-process-drain-unestablished", "result": "PASS"})
            self.assertEqual(verify_archive(path, SOURCE, "arm64", RUN, seal())["wrapper_cases"], 23)
            manifest["private_scratch_retirement"] = "v1"
            with self.assertRaisesRegex(ValueError, "supervised cases"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            wrapper["cases"].append({"case": "sqlite-scratch", "expected": "passed-process-pending-independent-review", "result": "PASS"})
            with self.assertRaisesRegex(ValueError, "supervised cases"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            wrapper["cases"].append({"case": "invalid-sqlite-scratch", "expected": "fixture-cleanup-unestablished", "result": "PASS"})
            self.assertEqual(verify_archive(path, SOURCE, "arm64", RUN, seal())["wrapper_cases"], 25)
            manifest["settings_only_qualification"] = "supervised-modal-v1"
            new_cases = {
                "settings-only": "passed-process-pending-independent-review",
                "settings-only-restart": "passed-process-pending-independent-review",
                "settings-cross-case": "prelaunch-refused",
                "settings-no-voice": "prelaunch-refused",
                "settings-wrong-ui": "prelaunch-refused",
                "settings-no-marker": "failed-or-blocked",
                "settings-pre-modal-deadline": "deadline-unestablished-drain",
                "settings-modal-deadline": "deadline-unestablished-drain",
            }
            with self.assertRaisesRegex(ValueError, "supervised cases"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            wrapper["cases"].extend({"case": n, "expected": e, "result": "PASS"} for n,e in new_cases.items())
            self.assertEqual(verify_archive(path, SOURCE, "arm64", RUN, seal())["wrapper_cases"], 33)
            manifest["settings_controls_contract"] = "private-profile-controls-v1"
            with self.assertRaisesRegex(ValueError, "private controls source inventory"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            for source in ("engine.rs", "engine/selected_profile.rs", "ui/settings_tree.rs"):
                manifest["fixture_source_sha256"]["crates/okur-core/src/" + source] = "c" * 64
            files["verify_native_profile_restart.py"] = b"fixed synthetic profile verifier"
            manifest["profile_verifier_sha256"] = digest(files["verify_native_profile_restart.py"])
            reviewed = verify_archive(path, SOURCE, "arm64", RUN, seal())
            self.assertEqual(reviewed["approved_digests"]["verify_native_profile_restart.py"],
                             manifest["profile_verifier_sha256"])
            files["verify_native_profile_restart.py"] += b" changed"
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())
            files["verify_native_profile_restart.py"] = b"fixed synthetic profile verifier"
            wrapper["cases"][-1]["expected"] = "passed-process-pending-independent-review"
            with self.assertRaisesRegex(ValueError, "supervised cases"):
                verify_archive(path, SOURCE, "arm64", RUN, seal())

    def test_new_restart_seal_requires_all_twenty_cases(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "bundle.zip"
            files, manifest = fixture()
            manifest["profile_restart_parameters"] = "exact-private-restart-v1"
            sha = archive(path, files, manifest)
            with self.assertRaises(ValueError):
                verify_archive(path, SOURCE, "arm64", RUN, sha)
            wrapper = json.loads(files["ps51-receipt.json"])
            wrapper["cases"].extend({"case": n, "expected": e, "result": "PASS"}
                                    for n, e in RESTART_CASES.items())
            files["ps51-receipt.json"] = json.dumps(wrapper).encode()
            manifest["wrapper_receipt_sha256"] = digest(files["ps51-receipt.json"])
            sha = archive(path, files, manifest)
            self.assertEqual(verify_archive(path, SOURCE, "arm64", RUN, sha)["wrapper_cases"], 20)

    def test_pending_build_never_counts_as_hosted_qualification(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "pending.zip"
            files, manifest = fixture()
            script = b"fixed diagnostic"
            files["test-native-ui-dialog.ps1"] = script
            manifest.update(foreground_qualification="guest-required-v1",
                            foreground_test_sha256=digest(script), foreground_gate_controls="v1",
                            profile_restart_parameters="exact-private-restart-v1")
            wrapper = json.loads(files["ps51-receipt.json"])
            wrapper["cases"].extend({"case": n, "expected": e, "result": "PASS"}
                                    for n, e in RESTART_CASES.items())
            wrapper["cases"].extend({"case": n, "expected": "prelaunch-refused", "result": "PASS"}
                                    for n in ("pending-foreground-not-authorized", "pending-wrong-foreground-test"))
            files["ps51-receipt.json"] = json.dumps(wrapper).encode()
            manifest["wrapper_receipt_sha256"] = digest(files["ps51-receipt.json"])
            receipt = {
                "source": SOURCE, "architecture": "arm64",
                "ui_executable_sha256": manifest["ui_executable_sha256"], "test_sha256": digest(script),
                "shown": False, "forced": False, "original_window_present_at_failure": True,
                "observed_exit_code": 0, "helper_diagnostic": "okur-ui: original dialog foreground confirmation expired",
            }
            def seal():
                files["native-ui-dialog.json"] = json.dumps(receipt).encode()
                manifest["native_ui_dialog_receipt_sha256"] = digest(files["native-ui-dialog.json"])
                return archive(path, files, manifest)
            sha = seal()
            with self.assertRaises(ValueError):
                verify_archive(path, SOURCE, "arm64", RUN, sha)
            with self.assertRaises(ValueError):
                verify_archive(path, SOURCE, "arm64", RUN, sha, pending_guest=True)
            # Synthetic receipt test only. The actual source comparison is
            # independently exercised against real hosted ZIPs.
            with patch("verify_preview_bundle.verify_source") as review:
                result = verify_archive(path, SOURCE, "arm64", RUN, sha, Path(root), pending_guest=True)
                self.assertEqual(result["hosted_package"], "not-qualified-foreground")
                self.assertTrue(result["staging_only"])
                self.assertEqual(result["wrapper_cases"], 22)
                review.assert_called_once()
                for field, value in (("forced", True), ("observed_exit_code", 1),
                                     ("original_window_present_at_failure", False),
                                     ("helper_diagnostic", "unrelated failure")):
                    old = receipt[field]
                    receipt[field] = value
                    with self.assertRaises(ValueError):
                        verify_archive(path, SOURCE, "arm64", RUN, seal(), Path(root), pending_guest=True)
                    receipt[field] = old

    def test_helper_diagnostic_is_never_reader_qualification(self):
        with TemporaryDirectory() as root:
            path = Path(root) / "helper.zip"
            files, original = fixture()
            script = b"fixed synthetic diagnostic script"
            helper = files["okur-ui.exe"]
            diagnostic = {
                "source": SOURCE, "architecture": "arm64", "target": ARCH["arm64"][0],
                "pe_machine": ARCH["arm64"][1], "github_run_id": RUN,
                "classification": "helper-only-diagnostic-not-reader-qualification",
                "source_gates": "passed", "browser_native_tests": "passed",
                "native_reader": "not-run", "wrapper_receipt_sha256": "d" * 64,
                "ui_executable_sha256": digest(helper), "test_sha256": digest(script),
            }
            hosted = {
                "source": SOURCE, "architecture": "arm64", "pid": 10, "session": 1,
                "creation_utc": "creation", "forced": False, "shown": False,
                "clean_exit": False, "observed_exit_code": 0,
                "ui_executable_sha256": digest(helper), "test_sha256": digest(script),
            }
            foreground = files["native-dialog-foreground.txt"]
            def make(extra=False):
                receipt = json.dumps(hosted).encode()
                diagnostic.update(hosted_dialog_receipt_sha256=digest(receipt),
                                  foreground_receipt_sha256=digest(foreground))
                with zipfile.ZipFile(path, "w") as z:
                    for name, content in (("okur-ui.exe", helper),
                                          ("test-native-ui-dialog.ps1", script),
                                          ("native-ui-dialog.json", receipt),
                                          ("native-dialog-foreground.txt", foreground),
                                          ("diagnostic-manifest.json", json.dumps(diagnostic))):
                        z.writestr(name, content)
                    if extra:
                        z.writestr("okur.exe", files["okur.exe"])
                return digest(path.read_bytes())
            sha = make()
            reviewed = verify_helper_diagnostic(path, SOURCE, "arm64", RUN, sha)
            self.assertEqual(reviewed["hosted_foreground"], "unestablished")
            self.assertEqual(reviewed["native_reader"], "not-authorized-by-diagnostic")
            with self.assertRaises(ValueError):
                verify_archive(path, SOURCE, "arm64", RUN, sha)
            for change in ("extra-reader", "forced", "unobserved-exit", "wrong-source"):
                with self.subTest(change=change):
                    old = hosted.copy()
                    if change == "forced":
                        hosted["forced"] = True
                    elif change == "unobserved-exit":
                        hosted["observed_exit_code"] = 1
                    elif change == "wrong-source":
                        hosted["source"] = "f" * 40
                    sha = make(extra=change == "extra-reader")
                    with self.assertRaises(ValueError):
                        verify_helper_diagnostic(path, SOURCE, "arm64", RUN, sha)
                    hosted.clear()
                    hosted.update(old)


if __name__ == "__main__":
    unittest.main()
