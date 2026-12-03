#!/usr/bin/env python3
"""Bounded documentary audit; no dependencies installed or resource content retained.
Run explicitly with network access. Not a compiler/parser or legal approval."""
import concurrent.futures
import csv
import hashlib
import pathlib
import re
import urllib.request

REV = "de59b54672b1e498a39ae3ca64cc24ec4af9667e"
BASE = f"https://raw.githubusercontent.com/liblouis/liblouis/{REV}/tables/"
ROOTS = [
    "unicode.dis", "en-ueb-g1.ctb", "en-ueb-g2.ctb", "en-us-comp8.ctb", "en-gb-comp8.ctb",
    "he-IL.utb", "he-IL-comp8.utb", "ru-litbrl.ctb", "ru-litbrl-detailed.utb", "ru-comp8.utb",
    "de-g0.utb", "de-g1.ctb", "de-g2.ctb", "de-de-comp8.ctb",
    "fr-bfu-comp6.utb", "fr-bfu-g2.ctb", "fr-bfu-comp8.utb",
    "Es-Es-G0.utb", "es-g1.ctb", "es-g2.ctb", "it-it-comp6.utb", "it-it-comp8.utb",
]
MAX_FILES, MAX_FILE, MAX_TOTAL = 160, 4*1024*1024, 16*1024*1024
def fetch(name):
    if not re.fullmatch(r"[A-Za-z0-9_.-]+", name) or name in (".", ".."):
        raise ValueError("unreviewed path " + name)
    with urllib.request.urlopen(BASE + name, timeout=15) as response:
        data = response.read(MAX_FILE + 1)
    if len(data) > MAX_FILE:
        raise ValueError("oversized " + name)
    source = data.decode("utf-8-sig")
    includes = set()
    unusual = []
    for line in source.splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        # Ordinary include is the only syntax evaluated here; flag variants.
        if line.split()[0] == "include":
            parts = line.split()
            if len(parts) < 2:
                unusual.append("missing operand")
                continue
            includes.update(parts[1].split(","))
        elif re.search(r"\binclude\s", line) and re.match(r"(?:nofor|noback|display)\s+include\b", line):
            unusual.append("nonstandard include")
    comments = "\n".join(line.strip("# ") for line in source.splitlines() if line.lstrip().startswith("#"))
    # Normalize whitespace for header heuristic, not final SPDX determination.
    header = " ".join(comments.split()).lower()
    lgpl = "gnu lesser general public license" in header or "gnu library general public license" in header
    if lgpl and re.search(r"(?:version|version of the license)\s+2\.1", header):
        license_hint = "LGPL-2.1-or-later" if "any later version" in header else "LGPL-2.1 review"
    elif lgpl and re.search(r"version\s+3\b", header):
        license_hint = "LGPL-3.0-or-later" if "any later version" in header else "LGPL-3.0 review"
    else:
        license_hint = "UNRESOLVED"
    metadata = [l[2:].strip() for l in source.splitlines() if l.startswith("#+")]
    authors = [l.strip("# ") for l in source.splitlines() if re.match(r"^#\s*copyright\b", l, re.I)]
    return dict(path=name, sha256=hashlib.sha256(data).hexdigest(), bytes=len(data),
                includes=";".join(sorted(includes)), header_license_hint=license_hint,
                metadata=";".join(metadata), copyright_notices="; ".join(authors),
                unresolved_syntax=";".join(unusual), distribution="REVIEW REQUIRED"), includes
def main():
    pending, seen, rows, edges = set(ROOTS), set(), {}, {}
    total = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as executor:
        while pending:
            if len(seen | pending) > MAX_FILES:
                raise ValueError("file cap")
            batch = sorted(pending); pending.clear()
            for row, children in executor.map(fetch, batch):
                name = row["path"]; seen.add(name); rows[name] = row; edges[name] = children
                total += row["bytes"]
                if total > MAX_TOTAL: raise ValueError("total cap")
                pending.update(children - seen - set(batch))
    def closure(name, active=()):
        if name in active or len(active) >= 32: raise ValueError("cycle/depth " + name)
        result = {name}
        for child in edges[name]:
            result |= closure(child, active + (name,))
        return result
    for root in ROOTS:
        files = closure(root)
        unresolved = sorted(f for f in files if rows[f]["header_license_hint"] == "UNRESOLVED" or rows[f]["unresolved_syntax"])
        print(root, len(files), "unresolved:", ",".join(unresolved) or "none")
    out = pathlib.Path(__file__).with_name("table-closure-3.40.csv")
    with out.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(next(iter(rows.values())).keys()), lineterminator="\n")
        writer.writeheader(); writer.writerows(rows[k] for k in sorted(rows))
    print("files", len(rows), "bytes fetched", total, "unresolved", sum(r["header_license_hint"] == "UNRESOLVED" for r in rows.values()))
if __name__ == "__main__":
    main()
