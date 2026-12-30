#!/usr/bin/env python3
"""Build-only qualification staging: never execute a candidate reader or installer."""
import argparse
import hashlib
import json
import re
import shutil
import stat
import struct
import subprocess
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MACHINES = {"x64": 0x8664, "arm64": 0xAA64}
ELF_MACHINES = {"x64": 0x003E, "arm64": 0x00B7}
NOTICES = {
    "LICENSE": "LICENSE",
    "NOTICE": "NOTICE",
    "xa11y-LICENSE": "crates/xa11y/LICENSE",
    "xa11y-IA2-LICENSE.txt": "docs/allaloud/licenses/xa11y-0.17.1-IA2-LICENSE.txt",
    "upstream-colors-NOTICE.txt": "crates/allaloud-core/locales/en-US/colors.txt",
}
MANIFEST = "SHA256SUMS"


def fail(message):
    raise ValueError(message)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def check_hash(value):
    if not re.fullmatch(r"[0-9a-f]{64}", value):
        fail("Expected a lowercase SHA-256.")


def source_sha():
    def git(*args):
        return subprocess.check_output(["git", "-C", str(ROOT), *args])
    if git("status", "--porcelain", "--untracked-files=no").strip():
        fail("Tracked working tree is not clean; stage an exact committed candidate.")
    result = git("rev-parse", "HEAD").decode().strip()
    if not re.fullmatch(r"[0-9a-f]{40}", result):
        fail("Expected exact source SHA.")
    return result


def fresh_directory(path):
    # The destination is never overwritten; the parent must exist and resolve
    # to an ordinary directory. Native runners may have symlinked temp roots.
    if path.exists() or path.is_symlink() or not path.parent.is_dir():
        fail("Destination must be a fresh directory under an existing parent.")
    path.mkdir(mode=0o700)


def regular_file(path):
    if path.is_symlink() or not path.is_file() or not stat.S_ISREG(path.stat().st_mode):
        fail("Only ordinary regular input files are admitted.")


def copy_qualified(binary, expected, destination):
    check_hash(expected)
    regular_file(binary)
    if digest(binary) != expected:
        fail("Qualified candidate binary SHA-256 mismatch.")
    shutil.copyfile(binary, destination)
    if digest(destination) != expected:
        fail("Staged binary SHA-256 mismatch.")


def pe_machine(path):
    """Inspect bounded PE headers only: executable PE32+, valid section table,
    non-DLL, and raw section spans present. This is not a signature check."""
    regular_file(path)
    size = path.stat().st_size
    with path.open("rb") as f:
        def read(offset, length):
            if offset < 0 or length < 0 or offset + length > size:
                fail("Truncated or invalid PE header/section span.")
            f.seek(offset)
            result = f.read(length)
            if len(result) != length:
                fail("Truncated PE header.")
            return result
        dos = read(0, 64)
        if dos[:2] != b"MZ":
            fail("Invalid DOS signature.")
        pe = struct.unpack_from("<I", dos, 60)[0]
        if pe < 64 or read(pe, 4) != b"PE\0\0":
            fail("Invalid PE offset or signature.")
        machine, sections, _, _, _, optional, characteristics = struct.unpack(
            "<HHIIIHH", read(pe + 4, 20))
        if (machine not in MACHINES.values() or not 1 <= sections <= 96
                or not characteristics & 0x0002 or characteristics & 0x2000):
            fail("Unsupported architecture, invalid section count, or not an executable image.")
        if optional < 112 or struct.unpack("<H", read(pe + 24, 2))[0] != 0x20B:
            fail("Expected a PE32+ executable optional header.")
        section_base = pe + 24 + optional
        table = read(section_base, sections * 40)
        raw_floor = section_base + len(table)
        for index in range(sections):
            raw_size, raw_offset = struct.unpack_from("<II", table, index * 40 + 16)
            if raw_size and (raw_offset < raw_floor or raw_offset + raw_size > size):
                fail("PE raw section data is outside the image.")
        return machine


def elf_machine(path):
    """Inspect bounded ELF64 little-endian executable/PIE headers only."""
    regular_file(path)
    size = path.stat().st_size
    if size < 64:
        fail("Truncated ELF header.")
    with path.open("rb") as f:
        hdr = f.read(64)
    if hdr[:4] != b"\x7fELF" or hdr[4] != 2 or hdr[5] != 1:
        fail("Expected a 64-bit little-endian ELF binary.")
    e_type, e_machine = struct.unpack_from("<HH", hdr, 16)
    if e_type not in (2, 3) or e_machine not in ELF_MACHINES.values():
        fail("Unsupported ELF type or architecture.")
    return e_machine


def files(stage):
    entries = []
    for path in stage.rglob("*"):
        if path.is_symlink():
            fail("Symlinks are not permitted in qualification packages.")
        if path.is_dir():
            continue
        regular_file(path)
        name = path.relative_to(stage).as_posix()
        if not re.fullmatch(r"[A-Za-z0-9_./ -]+", name) or any(
                part in (".", "..") for part in name.split("/")):
            fail("Unexpected package filename.")
        if name != MANIFEST:
            entries.append((name, path))
    return sorted(entries)


def seal(stage):
    manifest = stage / MANIFEST
    if manifest.exists() or manifest.is_symlink():
        fail("Refusing to replace existing manifest.")
    manifest.write_text("".join(f"{digest(path)}  {name}\n" for name, path in files(stage)),
                        encoding="ascii")
    verify(stage)


def verify(stage):
    manifest = stage / MANIFEST
    regular_file(manifest)
    expected = {}
    for line in manifest.read_text(encoding="ascii").splitlines():
        sha, delimiter, name = line.partition("  ")
        check_hash(sha)
        if not delimiter or not name or name in expected:
            fail("Malformed or duplicate manifest entry.")
        expected[name] = sha
    actual = {name: digest(path) for name, path in files(stage)}
    if not actual or actual != expected:
        fail("Package exact-file manifest mismatch.")


def tracked_file(source, destination):
    # Fetch only known admitted paths from the exact checkout. Sparse worktrees
    # may intentionally omit the upstream vendored notice.
    content = subprocess.check_output(["git", "-C", str(ROOT), "show", f"HEAD:{source}"])
    destination.write_bytes(content)


def notices(destination):
    if destination.is_symlink() or not destination.is_dir():
        fail('Expected existing ordinary notice directory.')
    if any((destination / name).exists() or (destination / name).is_symlink() for name in NOTICES):
        fail('Refusing to overwrite an existing notice.')
    for name, source in NOTICES.items():
        tracked_file(source, destination / name)


def receipt(stage, platform, architecture, sha, source):
    (stage / "BUILD.json").write_text(json.dumps({
        "purpose": "qualification-only-not-release",
        "platform": platform,
        "architecture": architecture,
        "source_commit": source,
        "input_binary_sha256": sha,
        "input_binary_provenance": "caller-identified qualified build; binary/source binding requires CI receipt",
        "native_activation_performed": False,
    }, indent=2) + "\n", encoding="utf-8")
    (stage / "SOURCE_COMMIT").write_text(source + "\n", encoding="ascii")


def windows(binary, expected, architecture, stage, archive):
    source = source_sha()
    if binary.name != 'AllAloud.exe':
        fail('Expected the independently qualified AllAloud.exe input.')
    if stage.resolve() == archive.resolve() or stage.resolve() in archive.resolve().parents:
        fail('Archive must be outside the stage.')
    if pe_machine(binary) != MACHINES[architecture]:
        fail("Candidate PE architecture mismatch.")
    if archive.exists() or archive.is_symlink() or not archive.parent.is_dir():
        fail("Archive must be a new file under an existing directory.")
    fresh_directory(stage)
    copy_qualified(binary, expected, stage / "AllAloud.exe")
    if pe_machine(stage / "AllAloud.exe") != MACHINES[architecture]:
        fail("Staged PE architecture mismatch.")
    tracked_file(".agents/scripts/verify-supervised-preview.ps1",
                 stage / "verify-supervised-preview.ps1")
    tracked_file("docs/allaloud/xa11y-windows-supervised-preflight-20261227.md",
                 stage / "QUALIFICATION.md")
    tracked_file("tests/packaging/WINDOWS-READ-ME-FIRST.txt", stage / "READ-ME-FIRST.txt")
    tracked_file("assets/allaloud-mark.png", stage / "AllAloud.png")
    notices(stage)
    receipt(stage, "windows", architecture, expected, source)
    seal(stage)
    # The archive deliberately contains no installer or ordinary-start shortcut.
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for name, path in files(stage) + [(MANIFEST, stage / MANIFEST)]:
            z.write(path, name)
    with zipfile.ZipFile(archive) as z:
        expected_files = {name: digest(path) for name, path in files(stage)}
        expected_files[MANIFEST] = digest(stage / MANIFEST)
        if len(z.namelist()) != len(expected_files) or set(z.namelist()) != set(expected_files):
            fail("Archive entry inventory mismatch.")
        for name, sha in expected_files.items():
            with z.open(name) as entry:
                if hashlib.file_digest(entry, "sha256").hexdigest() != sha:
                    fail("Archive entry digest mismatch.")
    print(f"{digest(archive)}  {archive.name}")


def windows_beta(binary, expected, ui_binary, ui_expected, architecture, stage, archive, profile="unspecified"):
    source = source_sha()
    if binary.name != 'AllAloud.exe':
        fail('Expected the independently qualified AllAloud.exe input.')
    if ui_binary.name != 'AllAloudUI.exe':
        fail('Expected the independently qualified AllAloudUI.exe input.')
    if stage.resolve() == archive.resolve() or stage.resolve() in archive.resolve().parents:
        fail('Archive must be outside the stage.')
    if pe_machine(binary) != MACHINES[architecture]:
        fail("Candidate AllAloud.exe PE architecture mismatch.")
    if pe_machine(ui_binary) != MACHINES[architecture]:
        fail("Candidate AllAloudUI.exe PE architecture mismatch.")
    if archive.exists() or archive.is_symlink() or not archive.parent.is_dir():
        fail("Archive must be a new file under an existing directory.")
    fresh_directory(stage)
    copy_qualified(binary, expected, stage / "AllAloud.exe")
    copy_qualified(ui_binary, ui_expected, stage / "AllAloudUI.exe")
    if pe_machine(stage / "AllAloud.exe") != MACHINES[architecture]:
        fail("Staged AllAloud.exe PE architecture mismatch.")
    if pe_machine(stage / "AllAloudUI.exe") != MACHINES[architecture]:
        fail("Staged AllAloudUI.exe PE architecture mismatch.")
    tracked_file("tests/packaging/Launch-AllAloud-Private-Beta.ps1",
                 stage / "Launch-AllAloud-Private-Beta.ps1")
    tracked_file(".agents/scripts/verify-supervised-preview.ps1",
                 stage / "verify-supervised-preview.ps1")
    tracked_file("docs/allaloud/closed-beta-acceptance-ledger-20261229.md",
                 stage / "QUALIFICATION.md")
    tracked_file("docs/allaloud/closed-beta-onboarding-guide.txt",
                 stage / "ONBOARDING-GUIDE.txt")
    tracked_file("tests/packaging/WINDOWS-BETA-READ-ME-FIRST.txt", stage / "READ-ME-FIRST.txt")
    tracked_file("assets/allaloud-mark.png", stage / "AllAloud.png")
    notices(stage)
    (stage / "BUILD.json").write_text(json.dumps({
        "purpose": "private-beta-candidate-not-public-release",
        "platform": "windows",
        "architecture": architecture,
        "build_profile": profile,
        "source_commit": source,
        "entry_point": "Launch-AllAloud-Private-Beta.ps1 -> AllAloud.exe control-center + AllAloudUI.exe",
        "default_reader_state": "off-until-user-starts",
        "input_binary_sha256": expected,
        "input_ui_binary_sha256": ui_expected,
        "signing": "unsigned portable archive (Authenticode/installer requires owner credentials)",
        "physical_x64_qualified": False,
        "native_activation_performed": False,
    }, indent=2) + "\n", encoding="utf-8")
    (stage / "SOURCE_COMMIT").write_text(source + "\n", encoding="ascii")
    seal(stage)
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for name, path in files(stage) + [(MANIFEST, stage / MANIFEST)]:
            z.write(path, name)
    with zipfile.ZipFile(archive) as z:
        expected_files = {name: digest(path) for name, path in files(stage)}
        expected_files[MANIFEST] = digest(stage / MANIFEST)
        if len(z.namelist()) != len(expected_files) or set(z.namelist()) != set(expected_files):
            fail("Archive entry inventory mismatch.")
        for name, sha in expected_files.items():
            with z.open(name) as entry:
                if hashlib.file_digest(entry, "sha256").hexdigest() != sha:
                    fail("Archive entry digest mismatch.")
    print(f"{digest(archive)}  {archive.name}")


def linux_beta(binary, expected, ui_binary, ui_expected, architecture, stage, archive):
    source = source_sha()
    if binary.name != "AllAloud":
        fail("Expected the independently qualified AllAloud ELF input.")
    if ui_binary.name != "AllAloudUI":
        fail("Expected the independently qualified AllAloudUI ELF input.")
    if stage.resolve() == archive.resolve() or stage.resolve() in archive.resolve().parents:
        fail("Archive must be outside the stage.")
    if elf_machine(binary) != ELF_MACHINES[architecture]:
        fail("Candidate AllAloud ELF architecture mismatch.")
    if elf_machine(ui_binary) != ELF_MACHINES[architecture]:
        fail("Candidate AllAloudUI ELF architecture mismatch.")
    if archive.exists() or archive.is_symlink() or not archive.parent.is_dir():
        fail("Archive must be a new file under an existing directory.")
    fresh_directory(stage)
    copy_qualified(binary, expected, stage / "AllAloud")
    copy_qualified(ui_binary, ui_expected, stage / "AllAloudUI")
    (stage / "AllAloud").chmod(0o755)
    (stage / "AllAloudUI").chmod(0o755)
    if elf_machine(stage / "AllAloud") != ELF_MACHINES[architecture]:
        fail("Staged AllAloud ELF architecture mismatch.")
    if elf_machine(stage / "AllAloudUI") != ELF_MACHINES[architecture]:
        fail("Staged AllAloudUI ELF architecture mismatch.")
    launcher = stage / "Launch-AllAloud-Linux-Private-Beta.sh"
    tracked_file("tests/packaging/Launch-AllAloud-Linux-Private-Beta.sh", launcher)
    launcher.chmod(0o755)
    tracked_file("docs/allaloud/linux-xa11y-capability-map-20261229.md", stage / "QUALIFICATION.md")
    tracked_file("tests/packaging/LINUX-BETA-READ-ME-FIRST.txt", stage / "READ-ME-FIRST.txt")
    tracked_file("assets/allaloud-mark.png", stage / "AllAloud.png")
    notices(stage)
    (stage / "BUILD.json").write_text(json.dumps({
        "purpose": "private-beta-qualification-candidate-not-public-release",
        "platform": "linux",
        "architecture": architecture,
        "source_commit": source,
        "entry_point": "Launch-AllAloud-Linux-Private-Beta.sh -> AllAloud control-center + AllAloudUI (GTK 4)",
        "default_reader_state": "off-until-user-starts",
        "supported_display_slice": "x11-with-atspi2-and-speech-dispatcher",
        "wayland_status": "hold-fail-closed-keyboard-fail-open-ordinary-input",
        "input_binary_sha256": expected,
        "input_ui_binary_sha256": ui_expected,
        "runtime_requirements": ["at-spi2-core", "libgtk-4-1", "speech-dispatcher", "espeak-ng"],
        "system_install_or_autostart": False,
        "native_activation_performed": False,
    }, indent=2) + "\n", encoding="utf-8")
    (stage / "SOURCE_COMMIT").write_text(source + "\n", encoding="ascii")
    seal(stage)
    with tarfile.open(archive, "x:gz") as tar:
        for name, path in files(stage) + [(MANIFEST, stage / MANIFEST)]:
            tar.add(path, arcname=name, recursive=False)
    with tarfile.open(archive, "r:gz") as tar:
        expected_files = {name: digest(path) for name, path in files(stage)}
        expected_files[MANIFEST] = digest(stage / MANIFEST)
        members = [m for m in tar.getmembers() if m.isfile()]
        names = [m.name for m in members]
        if len(names) != len(expected_files) or set(names) != set(expected_files):
            fail("Linux archive entry inventory mismatch.")
        for member in members:
            extracted = tar.extractfile(member)
            if extracted is None or hashlib.file_digest(extracted, "sha256").hexdigest() != expected_files[member.name]:
                fail("Linux archive entry digest mismatch.")
    print(f"{digest(archive)}  {archive.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    win = sub.add_parser("windows")
    win.add_argument("--binary", required=True, type=Path)
    win.add_argument("--sha256", required=True)
    win.add_argument("--architecture", required=True, choices=MACHINES)
    win.add_argument("--stage", required=True, type=Path)
    win.add_argument("--archive", required=True, type=Path)
    win_beta = sub.add_parser("windows-beta")
    win_beta.add_argument("--binary", required=True, type=Path)
    win_beta.add_argument("--sha256", required=True)
    win_beta.add_argument("--ui-binary", required=True, type=Path)
    win_beta.add_argument("--ui-sha256", required=True)
    win_beta.add_argument("--architecture", required=True, choices=MACHINES)
    win_beta.add_argument("--profile", default="unspecified", choices=("debug", "release", "unspecified"))
    win_beta.add_argument("--stage", required=True, type=Path)
    win_beta.add_argument("--archive", required=True, type=Path)
    lin_beta = sub.add_parser("linux-beta")
    lin_beta.add_argument("--binary", required=True, type=Path)
    lin_beta.add_argument("--sha256", required=True)
    lin_beta.add_argument("--ui-binary", required=True, type=Path)
    lin_beta.add_argument("--ui-sha256", required=True)
    lin_beta.add_argument("--architecture", required=True, choices=ELF_MACHINES)
    lin_beta.add_argument("--stage", required=True, type=Path)
    lin_beta.add_argument("--archive", required=True, type=Path)
    for name in ("seal", "verify", "notices"):
        command = sub.add_parser(name)
        command.add_argument("directory", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "windows":
            windows(args.binary, args.sha256, args.architecture, args.stage, args.archive)
        elif args.command == "windows-beta":
            windows_beta(
                args.binary,
                args.sha256,
                args.ui_binary,
                args.ui_sha256,
                args.architecture,
                args.stage,
                args.archive,
                profile=args.profile,
            )
        elif args.command == "linux-beta":
            linux_beta(
                args.binary,
                args.sha256,
                args.ui_binary,
                args.ui_sha256,
                args.architecture,
                args.stage,
                args.archive,
            )
        elif args.command == "seal":
            seal(args.directory)
        elif args.command == "verify":
            verify(args.directory)
        else:
            notices(args.directory)
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        parser.exit(2, f"Qualification packaging refused: {exc}\n")


if __name__ == "__main__":
    main()
