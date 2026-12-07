"""Read-only verification of an independently approved native test executable.

This does not authenticate a source revision, prove native playback, extract an
archive, or run the executable. The expected digest must come from the approved
hosted build receipt, not from the supplied executable or its adjacent file.
"""
from __future__ import annotations

import argparse
import hashlib
import hmac
import json
from pathlib import Path
import re
import struct
import sys
from typing import BinaryIO

MACHINES = {"x64": 0x8664, "arm64": 0xAA64}
MAX_PE_OFFSET = 1024 * 1024
BLOCK = 1024 * 1024


def verify_stream(stream: BinaryIO, expected_sha256: str, architecture: str) -> dict:
    if not re.fullmatch(r"[a-fA-F0-9]{64}", expected_sha256):
        raise ValueError("expected SHA-256 must be independently supplied as 64 hex digits")
    if architecture not in MACHINES:
        raise ValueError("unsupported native architecture")
    # Hash exactly the bytes inspected, in one sequential pass. This
    # does not claim that a mutable file cannot change after verification.
    stream.seek(0)
    digest = hashlib.sha256()
    count = 0

    def read(size: int) -> bytes:
        nonlocal count
        data = stream.read(size)
        count += len(data)
        digest.update(data)
        return data

    header = read(64)
    if len(header) != 64 or header[:2] != b"MZ":
        raise ValueError("missing DOS header")
    offset = struct.unpack_from("<I", header, 60)[0]
    if not 64 <= offset <= MAX_PE_OFFSET:
        raise ValueError("invalid bounded PE header offset")
    if len(read(offset - 64)) != offset - 64:
        raise ValueError("truncated PE header")
    pe = read(26)
    if len(pe) != 26 or pe[:4] != b"PE\x00\x00":
        raise ValueError("missing PE signature")
    machine = struct.unpack_from("<H", pe, 4)[0]
    optional_size = struct.unpack_from("<H", pe, 20)[0]
    characteristics = struct.unpack_from("<H", pe, 22)[0]
    magic = struct.unpack_from("<H", pe, 24)[0]
    if machine != MACHINES[architecture] or magic != 0x20B:
        raise ValueError("PE machine or PE32+ header does not match the approved native target")
    if optional_size < 112 or not characteristics & 2 or characteristics & 0x2000:
        raise ValueError("not an executable PE image")
    if len(read(optional_size - 2)) != optional_size - 2:
        raise ValueError("truncated optional header")
    while read(BLOCK):
        pass
    actual = digest.hexdigest()
    if not hmac.compare_digest(actual, expected_sha256.lower()):
        raise ValueError("executable SHA-256 mismatch")
    return {
        "sha256": actual,
        "bytes": count,
        "architecture": architecture,
        "pe_machine": f"0x{machine:04x}",
        "classification": "digest-and-header-only-not-native-execution",
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--expected-sha256", required=True)
    parser.add_argument("--architecture", choices=tuple(MACHINES), required=True)
    args = parser.parse_args()
    try:
        with args.executable.open("rb") as stream:
            result = verify_stream(stream, args.expected_sha256, args.architecture)
    except (OSError, ValueError) as error:
        # No local path, user content or device identity in the receipt.
        message = str(error) if isinstance(error, ValueError) else "unable to read executable"
        print(f"artifact verification failed: {message}", file=sys.stderr)
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
