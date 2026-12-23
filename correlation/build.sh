#!/usr/bin/env bash
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
base="$HOME/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr"
export CARGO_HOME="$base/cargo" RUSTUP_HOME="$base/rustup"
export PATH="$base/cargo/bin:$PATH" CARGO_TARGET_DIR="$HOME/.local/share/agentos-discovery-lab/p1-build/correlation"
export RUSTFLAGS="-C linker=$base/link/cc"
cargo build --offline --manifest-path "$src/Cargo.toml"
cargo test --offline --manifest-path "$src/Cargo.toml"
