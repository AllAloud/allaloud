#!/usr/bin/env bash
# Isolated exact-pin native/credit fixture only. No workspace dependency edits.
# Requires cached pinned Cargo sources, GIO headers, gdbus, dbus-run-session.
# Use hosted qualification or explicit D0-approved local build headroom.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
pin=${ALLALOUD_FIXTURE_PIN:-dc09f2af5f0670b5d8563754414ea9f21badbe7a}
case "$pin" in
    62065fc8cff060c7174cc7310ab471265203ae24|dc09f2af5f0670b5d8563754414ea9f21badbe7a|0c4a876f1c89ae70627c7281a311a0748080d03b|d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97) ;;
    *) echo "Unapproved shared fixture pin" >&2; exit 2 ;;
esac
common=0
retirement=0
case "$pin" in
    0c4a876f1c89ae70627c7281a311a0748080d03b) common=1 ;;
    d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97) common=1; retirement=1 ;;
esac
test "${ALLALOUD_W3_BINDING_REVIEW:-0}" = "$common"
test "${ALLALOUD_W3_RETIREMENT_REVIEW:-0}" = "$retirement"
target=${CARGO_TARGET_DIR:-"$repo/target"}
mkdir -p "$target"
test "$(df -Pk "$target" | awk 'NR==2{print $4}')" -ge 6291456
if test "$target" = "$repo/target"; then
    test "$(du -sk "$target" | awk '{print $1}')" -lt 1258291
fi
lab=$(mktemp -d "$target/doc-p01-native-credit.XXXXXX")
trap 'rm -rf -- "$lab"' EXIT
# No large corpus, no additional Git worktree. Exact source tree + fixture delta.
git -C "$repo" archive "$pin" Cargo.toml Cargo.lock rust-toolchain.toml crates | tar -xf - -C "$lab"
p="$here/zbus-proposal"
sources=("$HOME"/.cargo/registry/src/*/zbus-5.19.0)
test "${#sources[@]}" -eq 1 && test -d "${sources[0]}"
cp -a "${sources[0]}" "$lab/zbus"
(cd "$lab/zbus"; sha256sum -c "$p/source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/preallocation-limit.patch"
(cd "$lab/zbus"; sha256sum -c "$p/aggregate-zbus-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/aggregate-zbus.patch"
sources=("$HOME"/.cargo/registry/src/*/zvariant-5.15.0)
test "${#sources[@]}" -eq 1 && test -d "${sources[0]}"
cp -a "${sources[0]}" "$lab/zvariant"
(cd "$lab/zvariant"; sha256sum -c "$p/aggregate-zvariant-source.sha256")
patch --fuzz=0 -d "$lab/zvariant" -p1 < "$p/aggregate-zvariant.patch"
(cd "$lab/zbus"; sha256sum -c "$p/layout-zbus-source.sha256")
(cd "$lab/zvariant"; sha256sum -c "$p/layout-zvariant-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/layout-zbus.patch"
patch --fuzz=0 -d "$lab/zvariant" -p1 < "$p/layout-zvariant.patch"
(cd "$lab/zbus"; sha256sum -c "$p/header-zbus-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/header-zbus.patch"
(cd "$lab/zbus"; sha256sum -c "$p/control-zbus-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/control-zbus.patch"
(cd "$lab/zbus"; sha256sum -c "$p/queue-zbus-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/queue-zbus.patch"
(cd "$lab/zbus"; sha256sum -c "$p/signal-zbus-source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/signal-zbus.patch"
if test "${ALLALOUD_PENDING_DRAIN_REVIEW:-0}" = 1; then
    test "$retirement" = 1
    (cd "$lab/zbus"; sha256sum -c "$p/teardown-zbus-source.sha256")
    patch --fuzz=0 -d "$lab/zbus" -p1 < "$p/teardown-zbus.patch"
fi
cp "$here/shared-credit-review.rs" "$here/native-source-review.rs" "$lab/crates/okur-runtime/src/events/"
if test "$common" = 1; then
    cp "$here/w3-connection-binding-review.rs" "$lab/crates/okur-runtime/src/events/"
    if test "$retirement" = 1; then
        (cd "$lab/crates/okur-runtime/src/events"; sha256sum -c "$here/w3-retirement-binding-source.sha256")
        patch --fuzz=0 -d "$lab/crates/okur-runtime/src/events" -p1 < "$here/w3-retirement-binding.patch"
        if test "${ALLALOUD_PENDING_DRAIN_REVIEW:-0}" = 1; then
            cp "$here/w3-pending-drain-review.rs" "$lab/crates/okur-runtime/src/events/"
            printf '\ninclude!("w3-pending-drain-review.rs");\n' >> "$lab/crates/okur-runtime/src/events/w3-connection-binding-review.rs"
        fi
    fi
else
    cp "$here/native-credit-review.rs" "$here/connection-control-review.rs" "$lab/crates/okur-runtime/src/events/"
fi
cp "$here/native-command-review.rs" "$lab/crates/okur-runtime/src/"
# Only the temporary exact-pin archive receives the experimental field
# and module. No tracked shared source or public interface is modified.

# The measurement allocator is test-only and lives in the temporary
# binary. Ordinary historical fixtures can omit it.
cp "$here/native-heap-observation.rs" "$lab/crates/okur-runtime/src/"
cat >> "$lab/crates/okur-runtime/src/lib.rs" <<'RS'

#[cfg(test)]
mod linux_fixture_heap {
    include!("native-heap-observation.rs");
}
RS

if test "$common" = 1; then
    cat >> "$lab/crates/okur-runtime/src/events/shared-credit-review.rs" <<'RS'

mod native {
    include!("w3-connection-binding-review.rs");
}
RS
else
    cat >> "$lab/crates/okur-runtime/src/events/shared-credit-review.rs" <<'RS'

mod native {
    include!("native-credit-review.rs");
}
RS
fi
python3 - "$lab" "$pin" <<'PY'
from pathlib import Path
import sys
root=Path(sys.argv[1])
common=sys.argv[2] in ("0c4a876f1c89ae70627c7281a311a0748080d03b","d9f4da66e438377cec9c2ea7a9b4e3bfc5a77e97")
if not common:
    p=root/"crates/okur-runtime/src/live_state.rs"
    s=p.read_text()
    needle="pub(crate) struct SourceOrder {\n"
    assert s.count(needle)==1
    s=s.replace(needle,needle+"    #[cfg(test)]\n    pub(crate) fixture_connection_state: Arc<std::sync::atomic::AtomicUsize>,\n")
    needle="            publication: Mutex::new(()),\n"
    assert s.count(needle)==1
    s=s.replace(needle,needle+"            #[cfg(test)]\n            fixture_connection_state: Arc::new(std::sync::atomic::AtomicUsize::new(0)),\n")
    needle="        self.sources.push(Arc::new(SourceOrder::new(source)));"
    assert s.count(needle)==1
    s=s.replace(needle,'''
            // Lab-only: use the original provider's existing source records.
            // Multiple source IDs of the SAME registered incarnation must
            // share the same exclusive connection ownership flag.
            #[cfg(test)]
            let order = {
                let mut order = SourceOrder::new(source);
                if let Some(existing) = self.sources.iter().find(|o| o.source.provider == source.provider) {
                    order.fixture_connection_state = existing.fixture_connection_state.clone();
                }
                order
            };
            #[cfg(not(test))]
            let order = SourceOrder::new(source);
            self.sources.push(Arc::new(order));''')
    p.write_text(s)
p=root/"crates/okur-runtime/src/events/document_publication.rs"
s=p.read_text()
if not common:
    s=s.replace("mod scratch;\n","mod scratch;\n#[cfg(test)]\nmod connection_control_review { include!(\"connection-control-review.rs\"); }\n",1)
needle="    use okur_core::semantic_contract::*;\n"
assert s.count(needle)==1
p.write_text(s.replace(needle,needle+'''
    mod linux_fixture_review {
        include!("shared-credit-review.rs");
    }
'''))
if not common:
    p=root/"crates/okur-runtime/src/command_admission.rs"
    s=p.read_text()
    needle="mod tests {\n    use super::*;\n"
    assert s.count(needle)==1
    p.write_text(s.replace(needle,needle+"""
        mod linux_native_command_review {
            include!("native-command-review.rs");
        }
    """))
p=root/"Cargo.toml"
s=p.read_text()
assert "[patch.crates-io]" not in s
p.write_text(s+'''
[patch.crates-io]
zbus = { path = "zbus" }
zvariant = { path = "zvariant" }
''')
p=root/"crates/okur-runtime/Cargo.toml"
s=p.read_text()
assert "[dev-dependencies]" not in s
p.write_text(s+'''
[dev-dependencies]
zbus = { version = "=5.19.0", default-features = false, features = ["async-io", "blocking-api"] }
''')
PY
printf 'Shared pin: %s\n' "$pin"
sha256sum "$here/shared-credit-review.rs" "$here/native-source-review.rs" "$here/native-credit-review.rs" "$here/native-command-review.rs" "$here/w3-connection-binding-review.rs" "$p/"*.patch
export CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
# Only this temporary lockfile resolves the exact source-verified patches.
if ! cargo test --offline --manifest-path "$lab/Cargo.toml" -p okur-runtime --lib -j 1 --no-run --message-format=json > "$lab/build.json"; then
    # Cargo's structured compiler diagnostics go to stdout, not stderr.
    # Print actual errors before the temporary archive is removed.
    python3 - "$lab/build.json" <<'PYERR'
import json,sys
with open(sys.argv[1]) as f:
    for line in f:
        try:
            event=json.loads(line)
        except json.JSONDecodeError:
            continue
        if event.get("reason")=="compiler-message":
            message=event.get("message",{})
            if message.get("level") in ("error","failure-note"):
                print(message.get("rendered") or message.get("message","compiler error"),
                      file=sys.stderr,end="\n")
PYERR
    exit 101
fi
binary=$(python3 - "$lab/build.json" <<'PY'
import json,sys
bins=[]
for line in open(sys.argv[1]):
    event=json.loads(line)
    if event.get("reason")=="compiler-artifact" and event.get("target",{}).get("name")=="okur_runtime" and event.get("profile",{}).get("test") and event.get("executable"):
        bins.append(event["executable"])
assert len(bins)==1,bins
print(bins[0])
PY
)
test -x "$binary"
if test "$target" = "$repo/target"; then
    test "$(du -sk "$target" | awk '{print $1}')" -le 1572864
fi
if test "${ALLALOUD_ATOMIC_SCRATCH_ONLY:-0}" != 1; then
    "$binary" linux_fixture_ --nocapture
fi
bash "$here/check-native-credit.sh" "$binary"
