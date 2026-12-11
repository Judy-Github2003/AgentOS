#!/usr/bin/env bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/../.." && pwd)
build=$(realpath -m "${1:?build cache}")
export CARGO_TARGET_DIR="$build/target"
cd "$repo"
for version in 0.1.0 0.1.1; do
    mkdir -p "$build/payload/$version"
    AGENTOS_CORE_RELEASE="$version" cargo build --release --offline --locked --manifest-path offline/core/Cargo.toml
    install -m 755 "$CARGO_TARGET_DIR/release/agentos-core" "$build/payload/$version/"
done
cargo build --release --offline --locked --manifest-path offline/release/Cargo.toml
install -m 755 "$CARGO_TARGET_DIR/release/agentos-release" "$build/payload/0.1.0/"
cargo build --release --offline --locked --manifest-path runtime/Cargo.toml
install -m 755 "$CARGO_TARGET_DIR/release/agentos-business-runtime" "$build/payload/0.1.0/"
