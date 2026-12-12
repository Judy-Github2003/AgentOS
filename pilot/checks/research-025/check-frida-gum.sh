#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
source_dir=$(dirname -- "$(readlink -f -- "$0")")
evidence_dir=$(readlink -f -- "$1")
archive=$(readlink -f -- "$2")
test -d "$evidence_dir"
test "$(uname -m)" = x86_64
expected="541d4196242127273fd034bc10e775c0bf13b61049bed860556c6d85dd886ac9"
printf '%s  %s\n' "$expected" "$archive" | sha256sum -c -
build_dir=$(mktemp -d)
cleanup() {
    rm -f -- "$build_dir/frida-gum.h" "$build_dir/libfrida-gum.a" "$build_dir/agentos-gum-fixture"
    rmdir -- "$build_dir"
}
trap cleanup EXIT
cd "$build_dir"
tar -xf "$archive" ./frida-gum.h ./libfrida-gum.a
cc -Wall -Wextra -Werror -O0 -g -fno-omit-frame-pointer -ffunction-sections -fdata-sections \
    -Wl,--build-id=sha1 -Wl,--gc-sections -I. "$source_dir/gum-fixture.c" "$source_dir/probe-target.c" \
    -o agentos-gum-fixture libfrida-gum.a -ldl -lrt -lresolv -lm -pthread
{
    printf 'gum_devkit=Frida-17.5.1 platform=Linux-x86_64 linkage=static-Gum\n'
    uname -srmo
    cc --version | sed -n '1p'
    sha256sum "$archive" frida-gum.h libfrida-gum.a agentos-gum-fixture
    readelf -n agentos-gum-fixture
    readelf -d agentos-gum-fixture | grep NEEDED
} >"$evidence_dir/frida-gum-elf.txt"
timeout --kill-after=1s 20s ./agentos-gum-fixture 2>&1 | tee "$evidence_dir/frida-gum-attach-detach.log"
timeout --kill-after=1s 20s ./agentos-gum-fixture exit-with-hook 2>&1 | tee "$evidence_dir/frida-gum-target-exit.log"
printf 'normal_exit=0 exit_with_hook=0\n' | tee "$evidence_dir/frida-gum-summary.txt"
