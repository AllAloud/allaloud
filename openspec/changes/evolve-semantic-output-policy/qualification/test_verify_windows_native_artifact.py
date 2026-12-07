"""Synthetic header tests only; no executable is constructed or run on disk."""
import hashlib
import io
import struct
import unittest

from verify_windows_native_artifact import verify_stream


def header(machine: int) -> bytearray:
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    data[128:132] = b"PE\x00\x00"
    struct.pack_into("<H", data, 132, machine)
    struct.pack_into("<H", data, 148, 240)
    struct.pack_into("<H", data, 150, 2)
    struct.pack_into("<H", data, 152, 0x20B)
    return data


def check(data: bytes, arch: str, digest: str | None = None) -> dict:
    return verify_stream(io.BytesIO(data), digest or hashlib.sha256(data).hexdigest(), arch)


class Verification(unittest.TestCase):
    def test_exact_native_headers(self):
        for arch, machine in (("arm64", 0xAA64), ("x64", 0x8664)):
            result = check(header(machine), arch)
            self.assertEqual(result["architecture"], arch)
            self.assertEqual(result["bytes"], 512)

    def test_architecture_mismatch(self):
        with self.assertRaises(ValueError):
            check(header(0x8664), "arm64")

    def test_digest_mismatch(self):
        with self.assertRaises(ValueError):
            check(header(0xAA64), "arm64", "0" * 64)

    def test_invalid_expected_digest(self):
        with self.assertRaises(ValueError):
            check(header(0xAA64), "arm64", "untrusted")

    def test_invalid_or_truncated_headers(self):
        for data in (b"", b"MZ", header(0xAA64)[:150], header(0xAA64)[:200]):
            with self.assertRaises(ValueError):
                check(data, "arm64")

    def test_dll_and_wrong_magic_rejected(self):
        dll = header(0xAA64)
        struct.pack_into("<H", dll, 150, 0x2002)
        wrong_magic = header(0xAA64)
        struct.pack_into("<H", wrong_magic, 152, 0x10B)
        for data in (dll, wrong_magic):
            with self.assertRaises(ValueError):
                check(data, "arm64")

    def test_bounded_pe_offset(self):
        data = header(0xAA64)
        struct.pack_into("<I", data, 60, 0xFFFFFFFF)
        with self.assertRaises(ValueError):
            check(data, "arm64")


if __name__ == "__main__":
    unittest.main()
