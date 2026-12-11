#!/usr/bin/env bash
set -euo pipefail
umask 077
src=$(cd "$(dirname "$0")" && pwd)
base="$HOME/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr"
target="$HOME/.local/share/agentos-discovery-lab/p1-correlation"
mkdir -p "$target"
rust="$base/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustc"
opts=(--edition 2024 -C "linker=$base/link/cc" -C opt-level=1 -C force-frame-pointers=yes)
"$rust" "${opts[@]}" --crate-type cdylib "$src/marker.rs" -o "$target/libp1_base.so"
"$rust" "${opts[@]}" --cfg 'feature="count"' --crate-type cdylib "$src/marker.rs" -o "$target/libp1_count.so"
"$rust" "${opts[@]}" "$src/fixture.rs" -C link-arg=-Wl,--export-dynamic -L "$target" -l dylib=p1_base -C "link-arg=-Wl,-rpath,$target" -o "$target/p1-owned-client"
"$base/rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin/rustfmt" --version
