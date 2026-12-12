#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
source_dir=$(dirname -- "$(readlink -f -- "$0")")
evidence_dir=$(readlink -f -- "$1")
test -d "$evidence_dir"
if test "$(uname -m)" != x86_64; then
    echo "This fixture expects x86_64 Linux return registers." >&2
    exit 77
fi
build_dir=$(mktemp -d)
cleanup() {
    rm -f -- "$build_dir/agentos-probe-fixture" "$build_dir/agentos-probe-observer"
    rmdir -- "$build_dir"
}
trap cleanup EXIT
cd "$build_dir"
{
    uname -srmo
    cc --version | sed -n '1p'
    printf 'tracefs mounts:\n'
    grep ' tracefs ' /proc/mounts || true
    for file in /sys/kernel/btf/vmlinux /sys/kernel/tracing/uprobe_events; do
        if test -r "$file"; then printf 'readable %s\n' "$file"; else printf 'unavailable %s\n' "$file"; fi
    done
    for file in /proc/sys/kernel/unprivileged_bpf_disabled /proc/sys/kernel/perf_event_paranoid \
        /sys/bus/event_source/devices/uprobe/type /sys/bus/event_source/devices/uprobe/format/retprobe; do
        if test -r "$file"; then printf '%s=' "$file"; cat "$file"; fi
    done
    grep '^CapEff:' /proc/self/status
    if command -v bpftool >/dev/null; then
        bpftool version
    else
        echo 'bpftool executable unavailable'
    fi
    if test -r /proc/config.gz; then
        zcat /proc/config.gz | grep -E '^CONFIG_(PERF_EVENTS|UPROBES|UPROBE_EVENTS|BPF_SYSCALL)='
    fi
} >"$evidence_dir/uprobe-preflight.txt" 2>&1
cc -std=c11 -Wall -Wextra -Werror -O0 -g -fno-omit-frame-pointer -Wl,--build-id=sha1 -rdynamic -pthread \
    "$source_dir/probe-fixture.c" "$source_dir/probe-target.c" -o agentos-probe-fixture
cc -std=c11 -Wall -Wextra -Werror -O2 \
    "$source_dir/probe-observer.c" -o agentos-probe-observer

# Determine a file offset from the ELF symbol VA and executable load segment.
symbol_va=$(readelf -Ws agentos-probe-fixture | awk '$4 == "FUNC" && $8 == "agentos_probe_target" {print $2}' | sort -u)
test -n "$symbol_va"
exec_segment=$(readelf -Wl agentos-probe-fixture | awk '$1 == "LOAD" && $(NF-1) == "E" {print $2, $3, $5}')
read -r file_va segment_va segment_size <<<"$exec_segment"
relative=$((0x$symbol_va - segment_va))
test "$relative" -ge 0
test "$relative" -lt "$((segment_size))"
offset=$(printf '0x%x' "$((file_va + relative))")
{
    printf 'symbol_file_offset=%s\n' "$offset"
    readelf -n agentos-probe-fixture
    readelf -Wl agentos-probe-fixture
    readelf -Ws agentos-probe-fixture | grep ' agentos_probe_target$'
    sha256sum agentos-probe-fixture agentos-probe-observer
} >"$evidence_dir/owned-elf-provenance.txt"
timeout --kill-after=1s 20s ./agentos-probe-observer serial "$offset" 2>&1 | tee "$evidence_dir/uprobe-serial.log"
timeout --kill-after=1s 20s ./agentos-probe-observer parallel "$offset" 2>&1 | tee "$evidence_dir/uprobe-parallel.log"
