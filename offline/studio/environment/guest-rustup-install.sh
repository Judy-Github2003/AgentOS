#!/bin/sh
# Arguments are passed by the Rust installer from the bundled component lock.
set -eu
umask 077
source_url=$1
expected_sha=$2
expected_bytes=$3
version=$4
bootstrap_version=$5
manifest_sha=$6
export LC_ALL=C
test "$(uname -m)" = x86_64
case "$HOME" in /*) ;; *) echo "A Linux home directory is required." >&2; exit 2;; esac
case "$version" in *[!0-9.]*) exit 2;; esac
case "$source_url" in https://static.rust-lang.org/rustup/archive/*/x86_64-unknown-linux-gnu/rustup-init) ;; *) exit 2;; esac

# Use a versioned user directory without touching the user's normal Rustup home or shell.
base="$HOME/.agentos-environment-0.2.4"
test ! -L "$base"
mkdir -p -- "$base"
target="$base/rust-$version"
toolchain="$version-x86_64-unknown-linux-gnu"
unset RUSTUP_TOOLCHAIN
export RUSTUP_DIST_SERVER='https://static.rust-lang.org'
export RUSTUP_UPDATE_ROOT='https://static.rust-lang.org/rustup'

verify() {
    root=$1
    export CARGO_HOME="$root/cargo"
    export RUSTUP_HOME="$root/rustup"
    "$root/cargo/bin/rustup" --version | grep -F "rustup $bootstrap_version"
    "$root/rustup/toolchains/$toolchain/bin/rustc" --version | grep -F "rustc $version"
    "$root/rustup/toolchains/$toolchain/bin/cargo" --version | grep -F "cargo $version"
}

if test -e "$target" || test -L "$target"; then
    test -d "$target" && test ! -L "$target"
    verify "$target"
    echo 'AGENTOS_RUSTUP_ALREADY_READY'
    exit 0
fi

stage=$(mktemp -d -- "$base/.rust-stage.XXXXXXXX")
trap 'case "$stage" in "$base"/.rust-stage.*) test -n "$stage" && rm -rf -- "$stage";; esac' EXIT
trap 'exit 130' HUP INT TERM
curl --disable --proto '=https' --proto-redir '=https' --location --max-redirs 4 \
    --fail --silent --show-error --connect-timeout 15 --max-time 180 --max-filesize "$expected_bytes" \
    --output "$stage/rustup-init" "$source_url"
test "$(wc -c < "$stage/rustup-init")" -eq "$expected_bytes"
printf '%s  %s\n' "$expected_sha" "$stage/rustup-init" | sha256sum -c -
curl --disable --proto '=https' --proto-redir '=https' --location --max-redirs 4 \
    --fail --silent --show-error --connect-timeout 15 --max-time 180 --max-filesize 2097152 \
    --output "$stage/channel.toml" "https://static.rust-lang.org/dist/channel-rust-$version.toml"
printf '%s  %s\n' "$manifest_sha" "$stage/channel.toml" | sha256sum -c -
chmod 700 "$stage/rustup-init"
export CARGO_HOME="$stage/tools/cargo"
export RUSTUP_HOME="$stage/tools/rustup"
export RUSTUP_INIT_SKIP_PATH_CHECK=yes
"$stage/rustup-init" -y --profile minimal --no-modify-path --default-host x86_64-unknown-linux-gnu --default-toolchain "$toolchain"
verify "$stage/tools"
mv -T --no-clobber -- "$stage/tools" "$target"
test ! -e "$stage/tools"
verify "$target"
