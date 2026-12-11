#!/usr/bin/env bash
# Source this file to select the existing P0 Linux toolchain, or execute it to build P1.
set -eu
p1_repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
p1_tools="${AGENTOS_LAB_TOOLS:-$HOME/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr}"
if test -x "$p1_tools/link/cc"; then
    export CARGO_HOME="$p1_tools/cargo" RUSTUP_HOME="$p1_tools/rustup"
    export PATH="$CARGO_HOME/bin:$PATH"
    export CC="$p1_tools/link/cc" AR="$p1_tools/fedora/usr/bin/ar"
    export CFLAGS="-isystem $p1_tools/fedora/usr/include"
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$CC"
    if test -f /usr/lib64/libsqlite3.so.0; then
        export SQLITE3_LIB_DIR="$HOME/.local/share/agentos-discovery-lab/p1-build/system-libs"
        mkdir -p "$SQLITE3_LIB_DIR"
        ln -snf /usr/lib64/libsqlite3.so.0 "$SQLITE3_LIB_DIR/libsqlite3.so"
    fi
fi
export CARGO_TARGET_DIR="${AGENTOS_BUILD_DIR:-$HOME/.local/share/agentos-discovery-lab/p1-build/runtime}"
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    cargo build --locked --manifest-path "$p1_repo/runtime/Cargo.toml"
fi
