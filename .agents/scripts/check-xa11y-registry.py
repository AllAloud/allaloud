#!/usr/bin/env python3
"""Check exact registry identity for AllAloud's xa11y family (no native execution)."""
import json
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FAMILY = {"xa11y", "xa11y-core", "xa11y-windows", "xa11y-macos", "xa11y-linux"}
SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
VERSION = "0.17.1"
TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc", "aarch64-apple-darwin"]

def verify(packages, where, require_all=False):
    family = [p for p in packages if p["name"] in FAMILY]
    names = {p["name"] for p in family}
    if (require_all and names != FAMILY) or len(family) != len(names):
        raise SystemExit(f"{where}: missing or duplicate family identity: {family}")
    for p in family:
        if (p.get("version"), p.get("source")) != (VERSION, SOURCE):
            raise SystemExit(f"{where}: noncanonical xa11y package {p}")
    if not names:
        raise SystemExit(f"{where}: no xa11y packages resolved")
    print(f"{where}: {', '.join(sorted(names))} = {VERSION} registry only")

lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
verify(lock["package"], "Cargo.lock", True)
for target in TARGETS:
    for mode in ([], ["--all-features"], ["--no-default-features"]):
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target, *mode
        ], cwd=ROOT, text=True))
        ids = {n["id"] for n in metadata["resolve"]["nodes"]}
        verify([p for p in metadata["packages"] if p["id"] in ids], f"{target} {' '.join(mode) or 'default'}")
