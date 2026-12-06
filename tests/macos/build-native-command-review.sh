#!/bin/bash
# Review-only native overlay. Like the accepted Linux fixture, compile the
# existing contract test route from an isolated source archive. Never edit
# the checked-out common runtime, its dependency layers or its lockfile.
# No real input interception, speech, native action or production authority.
set -euo pipefail
test "$(uname -m)" = arm64
test "${GITHUB_ACTIONS:-}" = true
test -n "${RUNNER_TEMP:-}"
here="$(cd -- "$(dirname -- "$0")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
cd "$repo"
pin=0321f2cc5f6b34b177c1a224b1579d0b077c66b8
test "$(git rev-parse HEAD:crates/okur-runtime)" = "$(git rev-parse "$pin:crates/okur-runtime")"
test "$(git rev-parse HEAD:crates/okur-core)" = "$(git rev-parse "$pin:crates/okur-core")"
test "$(df -Pk "$RUNNER_TEMP" | awk 'NR==2{print $4}')" -ge 6291456
lab="$(mktemp -d "$RUNNER_TEMP/allaloud-mac-command.XXXXXX")"
trap 'rm -rf "$lab"' EXIT
git archive HEAD Cargo.toml Cargo.lock rust-toolchain.toml crates | tar -xf - -C "$lab"
cp "$here/doc-p01-native-command-review.rs" "$lab/crates/okur-runtime/src/macos-native-command-review.rs"
python3 - "$lab" "$repo" <<'PY'
from pathlib import Path
import sys
root, repo = map(Path, sys.argv[1:])
target=root/"crates/okur-runtime/src"
# Exactly the same owner implementation and structural translation, with
# only crate/module paths and include-file doc comment syntax adapted.
for name,dest in [
    ("focus_scope.rs","macos-focus-scope-review.rs"),
    ("scalar_service.rs","macos-scalar-service-review.rs"),
]:
    source=repo/"tests/macos/native-owner-source"/name
    s=source.read_text()
    s="\n".join("//"+line[3:] if line.startswith("//!") else line for line in s.splitlines())+"\n"
    if name=="scalar_service.rs":
        assert s.count("use crate::focus_scope::FocusScope;")==1
        assert s.count("use crate::typed_focus::{allowed, invalidation};")==1
        s=s.replace("use crate::focus_scope::FocusScope;","use super::focus_scope::FocusScope;")
        s=s.replace("use crate::typed_focus::{allowed, invalidation};","use super::{allowed, invalidation};")
        s=s.replace("okur_runtime::","crate::")
    (target/dest).write_text(s)
p=target/"command_admission.rs"
s=p.read_text()
needle="mod tests {\n    use super::*;\n"
assert s.count(needle)==1
p.write_text(s.replace(needle,needle+'''
    mod macos_native_command_review {
        include!("macos-native-command-review.rs");
    }
'''))
p=root/"crates/okur-runtime/Cargo.toml"
s=p.read_text()
assert "[dev-dependencies]" not in s and "[target." not in s
p.write_text(s+'''
[target.'cfg(target_os = "macos")'.dev-dependencies]
xa11y-macos.workspace = true
xa11y-core.workspace = true
okur-model.workspace = true
''')
PY
printf 'Shared pin: %s\n' "$pin"
shasum -a 256 "$here/doc-p01-native-command-review.rs" \
  "$here/native-owner-source/focus_scope.rs" "$here/native-owner-source/scalar_service.rs"
export CARGO_TARGET_DIR="$lab/target" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo fetch --locked --target aarch64-apple-darwin
cargo test --offline --manifest-path "$lab/Cargo.toml" -p okur-runtime --lib -j 2 --no-run --message-format=json > "$lab/build.json"
binary="$(python3 - "$lab/build.json" <<'PY'
import json,sys
bins=[]
for line in open(sys.argv[1]):
    event=json.loads(line)
    if event.get("reason")=="compiler-artifact" and event.get("target",{}).get("name")=="okur_runtime" and event.get("profile",{}).get("test") and event.get("executable"):
        bins.append(event["executable"])
assert len(bins)==1,bins
print(bins[0])
PY
)"
test -x "$binary"
# A temporary dev-only dependency edge may change workspace package
# dependencies, never external package versions/checksums.
python3 - "$lab/Cargo.lock" "$repo/Cargo.lock" <<'PY'
import sys,tomllib
def external(path):
    with open(path,"rb") as f:
        return {(p["name"],p["version"],p.get("source"),p.get("checksum")) for p in tomllib.load(f)["package"] if p.get("source")}
assert external(sys.argv[1]) <= external(sys.argv[2]), "Unexpected external dependency resolution"
PY
export ALLALOUD_ISOLATED_MACOS_COMMAND=1
mkdir -p diagnostics
status=0
for mode in scalar-command scalar-revision scalar-stop; do
  if test -f diagnostics/doc-p01-fixture-cleanup-blocked; then
    echo "BLOCKED: previous original provider did not exit"
    exit 1
  fi
  set +e
  bash "$here/run-doc-p01-shared-credit-scenario.sh" "$mode" "$binary" 2>&1 | tee "diagnostics/doc-p01-$mode.txt"
  result=${PIPESTATUS[0]}
  set -e
  if test "$result" -ne 0; then status=1; continue; fi
  if grep -Fq '"event":"native_macos_command","status":"BLOCKED"' "diagnostics/doc-p01-$mode.txt"; then
    echo "BLOCKED: native Accessibility permission not granted; no native pass claimed"
  else
    grep -F '"event":"native_macos_command","status":"PASS"' "diagnostics/doc-p01-$mode.txt" || status=1
    grep -F 'fixture_lifecycle cooperative_exit=true process_gone=true' "diagnostics/doc-p01-$mode.txt" || status=1
    if [[ "$mode" == scalar-stop ]]; then
      grep -F '"event":"native_macos_owner_stop","status":"PASS"' "diagnostics/doc-p01-$mode.txt" || status=1
    fi
  fi
done
exit "$status"
