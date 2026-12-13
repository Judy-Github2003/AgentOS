#!/bin/bash
# Rust supplies the pinned SDK path and embeds the repository's fixed fixtures
# after these definitions. No caller-selected files, target processes or options.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C
umask 077
[[ ${WSL_DISTRO_NAME:-} == AgentOS-Research-025 && $# == 0 ]] || exit 64

row() {
    printf '%s\t%s\t%s\n' "$1" "$2" "$3"
}

scratch=$(mktemp -d /tmp/agentos-selftest.XXXXXXXX)
trap 'rm -rf -- "$scratch"' EXIT
cd -- "$scratch"
export TMPDIR="$scratch"
mkdir evidence

# Keep each fixture independent, including on kernels with restricted perf/BPF.
report_failure() {
    local id=$1 code=$2
    if [[ $code == 124 || $code == 137 ]]; then
        row "$id" check_failed '自检超时，已停止本次测试'
    elif [[ $id == frida-gum ]] && grep -Fq 'FAILED' "$id.log"; then
        row frida-gum check_failed 'Frida Gum 实验开发包的 SHA-256 校验失败'
    elif grep -Eq 'Operation not permitted|Permission denied' "$id.log"; then
        row "$id" permission_required '当前权限不允许这项自检'
    elif [[ $code == 77 || $code == 78 ]]; then
        row "$id" probe_unavailable '当前内核未提供所需接口'
    else
        row "$id" check_failed "自检失败，退出码 $code"
    fi
}

run_suite() {
    if ! command -v cc >/dev/null || ! command -v timeout >/dev/null; then
        for name in ebpf uprobe ld-preload frida-gum; do
            row "$name" probe_unavailable '研究环境缺少 C 编译器或 timeout'
        done
        return
    fi

    if [[ ! -r /usr/include/linux/bpf.h ]]; then
        row ebpf probe_unavailable '缺少 Linux BPF 开发头文件'
    elif timeout -k 1s 6s cc -std=c11 -Wall -Werror ebpf-array.c -o ebpf-array >ebpf.log 2>&1 &&
         timeout -k 1s 3s ./ebpf-array >>ebpf.log 2>&1; then
        row ebpf ready '临时数组写入、读回和释放成功，仅验证 BPF Map'
    else
        report_failure ebpf "$?"
    fi

    if timeout -k 1s 12s bash check-uprobes.sh evidence >uprobe.log 2>&1 &&
       grep -Fxq 'summary threads=1 entry=12 return=12 lost=0 fixture_exit=0' evidence/uprobe-serial.log &&
       grep -Fxq 'summary threads=4 entry=48 return=48 lost=0 fixture_exit=0' evidence/uprobe-parallel.log; then
        row uprobe ready '单线程进入和返回各 12 次，四线程各 48 次，丢失 0 次'
    else
        report_failure uprobe "$?"
    fi

    if timeout -k 1s 8s bash check-ld-preload.sh evidence >ld-preload.log 2>&1 &&
       grep -Fxq 'threads=4 calls=128 observed=128 return_or_errno_errors=0 wrapped=1' evidence/ld-preload-regression.log; then
        row ld-preload ready '四线程 128 次调用，返回值和 errno 均一致'
    else
        report_failure ld-preload "$?"
    fi

    # Materialize the SDK in private scratch space before the original script
    # verifies its SHA-256 so the bytes cannot change between verification and use.
    if [[ -z $sdk_windows ]] || ! sdk=$(wslpath -u "$sdk_windows") || [[ ! -f $sdk ]]; then
        row frida-gum probe_unavailable '未找到 Frida Gum 17.5.1 实验开发包'
    elif [[ $(stat -c %s "$sdk") != 10746988 ]]; then
        row frida-gum check_failed 'Frida Gum 实验开发包大小与固定版本不符'
    elif timeout -k 1s 12s cp -- "$sdk" devkit.tar.xz >frida-gum.log 2>&1 &&
         timeout -k 1s 32s bash check-frida-gum.sh evidence devkit.tar.xz >>frida-gum.log 2>&1 &&
         grep -Fxq 'summary rounds=3 entry=24 leave=24 target_exit=0' evidence/frida-gum-attach-detach.log &&
         grep -Fxq 'normal_exit=0 exit_with_hook=0' evidence/frida-gum-summary.txt; then
        row frida-gum ready '17.5.1 自有程序完成 3 轮挂接与分离，进出回调各 24 次，正常退出'
    else
        report_failure frida-gum "$?"
    fi
}
