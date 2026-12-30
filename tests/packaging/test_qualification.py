"""Synthetic, non-executable packaging fixtures; native programs are never run."""
import hashlib
import stat
import struct
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
import zipfile

import qualification as q


def fake_elf(machine=0x003E, *, e_type=3, ei_class=2, ei_data=1):
    # Synthetic 64-bit ELF header fixture; non-executable.
    data = bytearray(64)
    data[:4] = b"\x7fELF"
    data[4] = ei_class
    data[5] = ei_data
    data[6] = 1
    struct.pack_into("<HH", data, 16, e_type, machine)
    return bytes(data)


def fake_pe(machine=0x8664, *, characteristics=2, optional_magic=0x20B, raw=512):
    # Synthetic header-plus-section; this fixture cannot be used as a reader.
    data = bytearray(544)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:68] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", data, 68, machine, 1, 0, 0, 0, 112, characteristics)
    struct.pack_into("<H", data, 88, optional_magic)
    struct.pack_into("<II", data, 216, 32, raw)
    return bytes(data)


class Packaging(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.addCleanup(self.temp.cleanup)

    def test_pe_architectures_and_rejections(self):
        path = self.root / "AllAloud.exe"
        for machine in q.MACHINES.values():
            path.write_bytes(fake_pe(machine))
            self.assertEqual(q.pe_machine(path), machine)
        for invalid in (
            b"MZ", bytes(512), fake_pe(0x014c), fake_pe(characteristics=0x2002),
            fake_pe(characteristics=0), fake_pe(optional_magic=0x10B),
            fake_pe(raw=0), fake_pe(raw=2**32-1), fake_pe()[:511],
        ):
            path.write_bytes(invalid)
            with self.assertRaises(ValueError):
                q.pe_machine(path)

    def test_exact_manifest_and_extra_file_refusal(self):
        stage = self.root / "stage"
        q.fresh_directory(stage)
        (stage / "folder").mkdir()
        member = stage / "folder" / "Name with spaces.txt"
        member.write_text("fixture")
        q.seal(stage)
        q.verify(stage)
        member.write_text("tamper")
        with self.assertRaises(ValueError):
            q.verify(stage)
        member.write_text("fixture")
        (stage / "extra").write_text("extra")
        with self.assertRaises(ValueError):
            q.verify(stage)
        (stage / "extra").unlink()
        member.unlink()
        with self.assertRaises(ValueError):
            q.verify(stage)

    def test_symlink_and_existing_destination_refusal(self):
        stage = self.root / "stage"
        q.fresh_directory(stage)
        with self.assertRaises(ValueError):
            q.fresh_directory(stage)
        (stage / "dangling").symlink_to(self.root / "missing")
        with self.assertRaises(ValueError):
            q.seal(stage)

    def test_expected_hash_and_path(self):
        binary = self.root / "AllAloud.exe"
        binary.write_bytes(fake_pe())
        output = self.root / "copy"
        with self.assertRaises(ValueError):
            q.copy_qualified(binary, "0"*64, output)
        self.assertFalse(output.exists())
        q.copy_qualified(binary, q.digest(binary), output)
        self.assertEqual(q.digest(output), q.digest(binary))

    @patch.object(q, "source_sha", return_value="1"*40)
    @patch.object(q, "tracked_file", side_effect=lambda source, target: target.write_text(source))
    def test_windows_archive_exact_content_and_wrong_arch(self, _tracked, _source):
        binary = self.root / "AllAloud.exe"
        binary.write_bytes(fake_pe())
        stage = self.root / "stage"
        archive = self.root / "archive.zip"
        with self.assertRaises(ValueError):
            q.windows(binary, q.digest(binary), "arm64", stage, archive)
        self.assertFalse(stage.exists())
        q.windows(binary, q.digest(binary), "x64", stage, archive)
        q.verify(stage)
        with zipfile.ZipFile(archive) as bundle:
            self.assertEqual(set(bundle.namelist()),
                             {name for name, _ in q.files(stage)} | {q.MANIFEST})
            self.assertIn("READ-ME-FIRST.txt", bundle.namelist())
            self.assertIn("verify-supervised-preview.ps1", bundle.namelist())
            self.assertNotIn("START-ALLALOUD.cmd", bundle.namelist())
            self.assertEqual(hashlib.sha256(bundle.read("AllAloud.exe")).hexdigest(), q.digest(binary))
        with self.assertRaises(ValueError):
            q.windows(binary, q.digest(binary), "x64", stage, archive)

    @patch.object(q, "source_sha", return_value="2"*40)
    @patch.object(q, "tracked_file", side_effect=lambda source, target: target.write_text(source))
    def test_windows_archive_extract_verify_and_tamper_detection(self, _tracked, _source):
        binary = self.root / "AllAloud.exe"
        binary.write_bytes(fake_pe(0xAA64))
        stage = self.root / "stage-arm64"
        archive = self.root / "archive-arm64.zip"
        q.windows(binary, q.digest(binary), "arm64", stage, archive)

        extracted = self.root / "consumer-extract"
        q.fresh_directory(extracted)
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(extracted)
        q.verify(extracted)
        self.assertEqual((extracted / "SOURCE_COMMIT").read_text().strip(), "2"*40)
        self.assertIn('"architecture": "arm64"', (extracted / "BUILD.json").read_text())
        self.assertTrue((extracted / "LICENSE").is_file())
        self.assertTrue((extracted / "NOTICE").is_file())

        # Any consumer-side corruption after extraction must fail q.verify().
        (extracted / "READ-ME-FIRST.txt").write_text("tampered")
        with self.assertRaises(ValueError):
            q.verify(extracted)

    @patch.object(q, "source_sha", return_value="3"*40)
    @patch.object(q, "tracked_file", side_effect=lambda source, target: target.write_text(source))
    def test_windows_private_beta_archive_bundles_both_exes_and_detects_tamper(
        self, _tracked, _source
    ):
        binary = self.root / "AllAloud.exe"
        ui_binary = self.root / "AllAloudUI.exe"
        binary.write_bytes(fake_pe(0xAA64))
        ui_binary.write_bytes(fake_pe(0xAA64))
        stage = self.root / "stage-beta-arm64"
        archive = self.root / "beta-arm64.zip"

        # Architecture mismatch on AllAloudUI.exe must be refused before staging.
        wrong_ui = self.root / "wrong" / "AllAloudUI.exe"
        wrong_ui.parent.mkdir()
        wrong_ui.write_bytes(fake_pe(0x8664))
        with self.assertRaises(ValueError):
            q.windows_beta(
                binary, q.digest(binary), wrong_ui, q.digest(wrong_ui), "arm64", stage, archive
            )
        self.assertFalse(stage.exists())

        q.windows_beta(
            binary, q.digest(binary), ui_binary, q.digest(ui_binary), "arm64", stage, archive
        )
        extracted = self.root / "beta-extract"
        q.fresh_directory(extracted)
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(extracted)
        q.verify(extracted)
        self.assertTrue((extracted / "AllAloud.exe").is_file())
        self.assertTrue((extracted / "AllAloudUI.exe").is_file())
        self.assertTrue((extracted / "Launch-AllAloud-Private-Beta.ps1").is_file())
        self.assertTrue((extracted / "ONBOARDING-GUIDE.txt").is_file())
        self.assertIn('"default_reader_state": "off-until-user-starts"',
                      (extracted / "BUILD.json").read_text())
        (extracted / "AllAloudUI.exe").write_bytes(b"corrupted")
        with self.assertRaises(ValueError):
            q.verify(extracted)

    def test_elf_architectures_and_rejections(self):
        path = self.root / "AllAloud"
        for machine in q.ELF_MACHINES.values():
            path.write_bytes(fake_elf(machine))
            self.assertEqual(q.elf_machine(path), machine)
        for invalid in (
            b"\x7fELF",
            fake_elf(0x0003),
            fake_elf(e_type=1),
            fake_elf(ei_class=1),
            fake_elf(ei_data=2),
        ):
            path.write_bytes(invalid)
            with self.assertRaises(ValueError):
                q.elf_machine(path)

    @patch.object(q, "source_sha", return_value="4"*40)
    @patch.object(q, "tracked_file", side_effect=lambda source, target: target.write_text(source))
    def test_linux_private_beta_archive_bundles_both_elfs_preserves_exec_and_detects_tamper(
        self, _tracked, _source
    ):
        binary = self.root / "AllAloud"
        ui_binary = self.root / "AllAloudUI"
        binary.write_bytes(fake_elf(0x003E))
        ui_binary.write_bytes(fake_elf(0x003E))
        stage = self.root / "stage-linux-x64"
        archive = self.root / "beta-linux-x64.tar.gz"

        wrong_ui = self.root / "wrong" / "AllAloudUI"
        wrong_ui.parent.mkdir()
        wrong_ui.write_bytes(fake_elf(0x00B7))
        with self.assertRaises(ValueError):
            q.linux_beta(
                binary, q.digest(binary), wrong_ui, q.digest(wrong_ui), "x64", stage, archive
            )
        self.assertFalse(stage.exists())

        q.linux_beta(
            binary, q.digest(binary), ui_binary, q.digest(ui_binary), "x64", stage, archive
        )
        extracted = self.root / "linux-extract"
        q.fresh_directory(extracted)
        with tarfile.open(archive, "r:gz") as tar:
            tar.extractall(extracted)
        q.verify(extracted)
        self.assertTrue((extracted / "AllAloud").stat().st_mode & stat.S_IXUSR)
        self.assertTrue((extracted / "AllAloudUI").stat().st_mode & stat.S_IXUSR)
        self.assertTrue((extracted / "Launch-AllAloud-Linux-Private-Beta.sh").stat().st_mode & stat.S_IXUSR)
        self.assertIn('"default_reader_state": "off-until-user-starts"',
                      (extracted / "BUILD.json").read_text())
        self.assertIn('"system_install_or_autostart": false',
                      (extracted / "BUILD.json").read_text())
        (extracted / "AllAloud").write_bytes(b"tampered")
        with self.assertRaises(ValueError):
            q.verify(extracted)


if __name__ == "__main__":
    unittest.main()
