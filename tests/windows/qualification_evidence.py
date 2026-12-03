"""Strict attempt-bound validation of synthetic native diagnostic artifacts."""
import hashlib
import json
from pathlib import Path
import re

SHA = re.compile(r"^[0-9a-f]{40}$")
DIGEST = re.compile(r"^[0-9a-f]{64}$")
def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def strict_json(text):
    return json.loads(text, object_pairs_hook=_unique_object,
                      parse_constant=lambda value: (_ for _ in ()).throw(ValueError("nonfinite JSON number")))


STATUS = {"passed", "failed", "blocked", "unsupported", "not-tested", "not-run", "not-reached", "info"}

def validate_artifact(root, arch, commit, run_id, attempt):
    """Return a blocker string rather than treating malformed evidence as a pass."""
    try:
        if not isinstance(commit, str) or not SHA.fullmatch(commit) or not run_id or not attempt:
            raise ValueError("missing expected run identity")
        m = strict_json((root / "qualification-evidence.json").read_text(encoding="utf-8-sig"))
        expected = {"schema": 1, "commit": commit, "run_id": run_id,
                    "run_attempt": attempt, "architecture": arch, "os_architecture": arch,
                    "machine": 43620 if arch == "arm64" else 34404, "build_profile": "release"}
        for key, value in expected.items():
            if type(m.get(key)) is not type(value) or m.get(key) != value:
                raise ValueError(f"manifest {key} mismatch")
        if not SHA.fullmatch(m["compiled_commit"]) or not DIGEST.fullmatch(m["build_inputs"]):
            raise ValueError("invalid build identity")
        if (not isinstance(m["compiler"], str) or not m["compiler"].strip()
                or not isinstance(m["os_build"], str) or not m["os_build"].isdigit()
                or m["interactive"] is not True or type(m["session"]) is not int or m["session"] <= 0):
            raise ValueError("invalid compiler or interactive environment")
        if m["shell_architecture"] not in ("x64", "arm64", "x86"):
            raise ValueError("unknown shell architecture")
        if not isinstance(m["executable_hashes"], dict) or set(m["executable_hashes"]) != {"okur.exe", "okur-ui.exe", "okur-lab.exe"}:
            raise ValueError("missing executable identity")
        if not all(DIGEST.fullmatch(x) for x in m["executable_hashes"].values()):
            raise ValueError("invalid executable checksum")
        files = m["files"]
        if not isinstance(files, dict) or not files:
            raise ValueError("empty or invalid artifact inventory")
        if root.is_symlink() or any(p.is_symlink() for p in root.rglob("*")):
            raise ValueError("symlink in artifact")
        actual = {p.relative_to(root).as_posix() for p in root.rglob("*")
                  if p.is_file() and p != root / "qualification-evidence.json"}
        if set(files) != actual:
            raise ValueError("artifact inventory mismatch")
        for name, digest in files.items():
            p = root / name
            if p.is_symlink() or not DIGEST.fullmatch(digest):
                raise ValueError("invalid artifact member")
            with p.open("rb") as stream:
                actual_digest = hashlib.file_digest(stream, "sha256").hexdigest()
            if actual_digest != digest:
                raise ValueError(f"artifact checksum mismatch: {name}")
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as exc:
        return f"Invalid or missing qualification evidence: {exc}"
    return None

def validate_rows(rows, required=()):
    if not isinstance(rows, list) or not rows:
        raise ValueError("empty or invalid scenario report")
    seen = set()
    required = set(required)
    for row in rows:
        if not isinstance(row, dict) or not isinstance(row.get("name"), str) or not row["name"]:
            raise ValueError("missing scenario identity")
        if row.get("status") not in STATUS:
            raise ValueError("unknown status")
        if row["status"] == "info" and row["name"] in required:
            raise ValueError("informational row shadows required outcome: " + row["name"])
        if row["status"] != "info":
            if row["name"] in seen:
                raise ValueError("duplicate scenario outcome: " + row["name"])
            seen.add(row["name"])
    missing = set(required) - seen
    if missing:
        raise ValueError("missing expected scenarios: " + ", ".join(sorted(missing)))

def read_native_manifest(root):
    """Call only after validate_artifact has succeeded."""
    return strict_json((root / "qualification-evidence.json").read_text(encoding="utf-8-sig"))

def validate_live_environment(suite_dir, arch):
    """A PE check alone does not demonstrate which process ran or which desktop was used."""
    expected = 43620 if arch == "arm64" else 34404
    try:
        env = strict_json((suite_dir / "native-environment.json").read_text(encoding="utf-8-sig"))
        if (env["native_machine"] != expected or type(env["session"]) is not int or env["session"] <= 0 or env["interactive"] is not True
                or env["input_desktop"] != "Default" or env["thread_desktop"] != "Default"
                or not env["os_build"] or env["qpc_frequency"] <= 0):
            raise ValueError("native desktop or OS identity mismatch")
        rows = [strict_json(line) for line in (suite_dir / "process-architecture.jsonl").read_text(
            encoding="utf-8-sig").splitlines() if line.strip()]
        readers = [r for r in rows if r["role"] == "reader"]
        if not readers:
            raise ValueError("no actual running reader architecture evidence")
        for row in readers:
            if (row["native_machine"] != expected or row["effective_machine"] != expected
                    or row["process_machine"] != 0 or row["emulated"] is not False
                    or row["session"] != env["session"]):
                raise ValueError("reader execution architecture/session mismatch")
        if suite_dir.name.startswith(("Chrome", "Edge", "Firefox")) or suite_dir.name == "LargeDocument":
            if not any(r["role"] == "browser-foreground" and r["native_machine"] == expected
                       and r["session"] == env["session"] and r["effective_machine"] in (34404, 43620, 332)
                       and r["emulated"] == (r["process_machine"] != 0) for r in rows):
                raise ValueError("browser runtime architecture missing")
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as exc:
        return f"Native readiness evidence incomplete: {exc}"
    return None
