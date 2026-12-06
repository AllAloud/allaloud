#!/usr/bin/env bash
# Build and test the dependency proposal only; no workspace dependency changes.
# Run from this Linux worktree on aiserver with existing cached registry sources.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
target="$repo/target"
# Keep the fixture within the allocated worktree budget.
test "$(df -Pk "$repo" | awk 'NR==2{print $4}')" -ge 6291456
mkdir -p "$target"
test "$(du -sk "$target" | awk '{print $1}')" -lt 1258291
mode=${1:-frame}
case "$mode" in frame|aggregate) ;; *) exit 2 ;; esac
lab=$(mktemp -d "$target/doc-p01-zbus.XXXXXX")
trap 'rm -rf -- "$lab"' EXIT
sources=("$HOME"/.cargo/registry/src/*/zbus-5.19.0)
test "${#sources[@]}" -eq 1 && test -d "${sources[0]}"
cp -a "${sources[0]}" "$lab/zbus"
(cd "$lab/zbus"; sha256sum -c "$here/source.sha256")
patch --fuzz=0 -d "$lab/zbus" -p1 < "$here/preallocation-limit.patch"
if test "$mode" = aggregate; then
    sources=("$HOME"/.cargo/registry/src/*/zvariant-5.15.0)
    test "${#sources[@]}" -eq 1 && test -d "${sources[0]}"
    cp -a "${sources[0]}" "$lab/zvariant"
    (cd "$lab/zvariant"; sha256sum -c "$here/aggregate-zvariant-source.sha256")
    (cd "$lab/zbus"; sha256sum -c "$here/aggregate-zbus-source.sha256")
    patch --fuzz=0 -d "$lab/zvariant" -p1 < "$here/aggregate-zvariant.patch"
    patch --fuzz=0 -d "$lab/zbus" -p1 < "$here/aggregate-zbus.patch"
fi
mkdir -p "$lab/probe/src"
cp "$here/probe.rs" "$lab/probe/src/main.rs"
cat > "$lab/probe/Cargo.toml" <<'TOML'
[package]
name = "allaloud-doc-p01-zbus-probe"
version = "0.0.0"
edition = "2024"

[workspace]

[dependencies]
zbus = { path = "../zbus", default-features = false, features = ["async-io", "blocking-api"] }

[profile.dev]
opt-level = 1
debug = 0

[profile.dev.package."*"]
opt-level = 3
TOML
if test "$mode" = aggregate; then
    sed -i 's/name = "allaloud-doc-p01-zbus-probe"/name = "allaloud-doc-p01-zbus-aggregate-probe"/' "$lab/probe/Cargo.toml"
    cat >> "$lab/probe/Cargo.toml" <<'TOML'

[patch.crates-io]
zvariant = { path = "../zvariant" }
TOML
    mkdir -p "$lab/probe/src/bin"
    cp "$here/aggregate-probe.rs" "$lab/probe/src/bin/aggregate.rs"
fi
cp "$repo/Cargo.lock" "$lab/probe/Cargo.lock"
export CARGO_TARGET_DIR="$target" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --offline --manifest-path "$lab/probe/Cargo.toml" -j 2
test "$(du -sk "$target" | awk '{print $1}')" -le 1572864
if test "$mode" = aggregate; then
    bash "$here/check-frame.sh" "$target/debug/allaloud-doc-p01-zbus-aggregate-probe"
    bash "$here/check-frame.sh" "$target/debug/aggregate"
else
    bash "$here/check-frame.sh" "$target/debug/allaloud-doc-p01-zbus-probe"
fi
