#!/bin/bash
# Studio appends the quoted Windows lab directory and run_ce_lab. No target,
# script, command line or process identifier comes from a caller.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C
umask 077
[[ ${WSL_DISTRO_NAME:-} == AgentOS-Research-025 && $# == 0 && $EUID == 65534 ]] || exit 64
readonly deps_name=ce-debian-1.3.1-amd64.tar
readonly deps_sha=0a193ec3a7213d868ea672505ed8eb89747a9f24e2ddc6d136bbeef1e9d6339b

both() {
    printf 'ce-community\t%s\t%s\ncescan\t%s\t%s\n' "$1" "$2" "$1" "$2"
    exit 0
}

# A small launch guard needs Linux kernel interfaces and the guest C compiler.
# Restrict file access, deny socket creation and tracing, then run one of four
# fixed self-tests. All UI and Lua work happens after dropping access to /proc.
build_guard() {
    cat > guard.c <<'CE_GUARD'
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/seccomp.h>
#include <errno.h>
#include <stddef.h>
#include <sys/socket.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

static void allow(int rules, const char *path, unsigned long long rights) {
    int fd = open(path, O_PATH | O_CLOEXEC);
    struct landlock_path_beneath_attr p = { .allowed_access = rights, .parent_fd = fd };
    if (fd < 0 || syscall(SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH, &p, 0))
        _exit(77);
    close(fd);
}
#define BLOCK(nr) BPF_JUMP(BPF_JMP|BPF_JEQ|BPF_K, SYS_##nr, 0, 1), BPF_STMT(BPF_RET|BPF_K, SECCOMP_RET_ERRNO|EPERM)
int main(int argc, char **argv) {
    if (argc != 2 || argv[1][1] != 0 || getuid() != 65534 || prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0))
        return 77;
    const unsigned long long read_rights = LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR;
    const unsigned long long handled = (LANDLOCK_ACCESS_FS_TRUNCATE << 1) - 1;
    struct landlock_ruleset_attr a = { .handled_access_fs = handled };
    int rules = syscall(SYS_landlock_create_ruleset, &a, sizeof(a), 0);
    if (rules < 0) return 77;
    allow(rules, "./usr", read_rights);
    allow(rules, "./usr/bin", LANDLOCK_ACCESS_FS_EXECUTE);
    allow(rules, "/usr/lib", read_rights);
    allow(rules, "/lib64/ld-linux-x86-64.so.2", LANDLOCK_ACCESS_FS_EXECUTE);
    allow(rules, "/dev/null", LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_WRITE_FILE);
    allow(rules, "./private", handled & ~LANDLOCK_ACCESS_FS_EXECUTE);
    if (syscall(SYS_landlock_restrict_self, rules, 0) || chdir("private"))
        return 77;
    close(rules);
    struct sock_filter code[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JGE | BPF_K, 0x40000000, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BLOCK(socket), BLOCK(connect), BLOCK(ptrace), BLOCK(process_vm_readv), BLOCK(process_vm_writev),
        BLOCK(pidfd_open), BLOCK(pidfd_getfd), BLOCK(io_uring_setup), BLOCK(bpf), BLOCK(perf_event_open),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = { .len = sizeof(code) / sizeof(code[0]), .filter = code };
    if (prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog)) return 77;
    if (open("/proc", O_RDONLY | O_DIRECTORY) >= 0 || errno != EACCES ||
        socket(AF_INET, SOCK_STREAM, 0) >= 0 || errno != EPERM)
        return 77;
    switch (argv[1][0]) {
    case 'H': execl("../usr/bin/cescan", "cescan", "--help", (char *)0); break;
    case 'C': execl("../usr/bin/cescan", "cescan", "lua", "-e",
        "local target={42,37,51,29}; local expected={8,3,1,1}; local keep={}; local counts={};"
        "for i=0,63 do keep[i]=true end;"
        "for round=0,3 do "
        " local n=0; local key=target[round+1];"
        " for i=0,63 do "
        "  local rank=(i*13)%64;"
        "  local match=rank<expected[round+1] or (rank>=8*round and rank<8*round+4);"
        "  local value=match and key or (1000+round*64+i);"
        "  keep[i]=keep[i] and value==key;"
        "  if keep[i] then n=n+1 end;"
        " end;"
        " assert(n==expected[round+1]); counts[round+1]=n;"
        "end;"
        "local total=1999*2+555*3-100; assert(total==5563 and keep[0]);"
        "print('CE_LAB slots=64 counts='..table.concat(counts,',')..' sole=0 cart_cents='..total)",
        (char *)0); break;
    case 'G': execl("../usr/bin/cheatengine", "cheatengine", (char *)0); break;
    case 'T': execl("../usr/bin/cetutorial", "cetutorial", (char *)0); break;
    }
    return 78;
}
CE_GUARD
    timeout -k 1s 4s cc -O2 -Wall -Werror guard.c -o guard > build.log 2>&1 ||
        both probe_unavailable '研究环境不支持所需的 Linux 隔离接口或编译失败'
}

guarded() {
    timeout -k 1s 2s env -i PATH=/usr/bin:/bin HOME="$PWD/private" TMPDIR="$PWD/private" LANG=C.UTF-8 \
        XDG_RUNTIME_DIR="$PWD/private" FONTCONFIG_FILE="$PWD/private/fonts.conf" \
        LD_LIBRARY_PATH="$lib:$lib/libproxy" QT_PLUGIN_PATH="$lib/qt6/plugins" QT_QPA_PLATFORM=minimal \
        QT_DEBUG_BACKINGSTORE=1 ./guard "$1" </dev/null
}

# Qt minimal flushes real backing stores. Check a second frame as well as
# seeing the event loop stay alive until timeout. Separate the two windows.
draw() {
    local test_id=$1 size=$2 rc=0
    guarded "$test_id" > "$test_id.log" 2>&1 || rc=$?
    [[ $rc == 124 && -s private/output0001.png ]] &&
        grep -Fq 'flush() saving contents to output0001.png' "$test_id.log" &&
        [[ $(od -An -tx1 -N8 private/output0001.png | tr -d ' \n') == 89504e470d0a1a0a ]] &&
        [[ $(od -An --endian=big -tu4 -j16 -N8 private/output0001.png | xargs) == "$size" ]] &&
        [[ $(stat -c%s private/output0001.png) -gt 10000 ]] &&
        mkdir "$test_id" && mv -- private/output*.png "$test_id/"
}

run_ce_lab() {
    [[ $# == 0 && -n ${lab_windows:-} ]] || exit 64
    local lab ce deps lib item status=0
    lab=$(wslpath -u "$lab_windows") || both probe_unavailable '无法转换本机研究目录'
    [[ "$lab" == /mnt/*/AgentOS-Discovery-Lab && -d "$lab" ]] ||
        both probe_unavailable '请先准备 AgentOS 研究目录'
    ce="$lab/research-025/assets/ce-review/cheat-engine-linux_1.3.1_amd64.deb"
    deps="$lab/ce-027/assets/$deps_name"
    [[ -f "$ce" && ! -L "$ce" ]] || both probe_unavailable '缺少研究版 CE 1.3.1 原始包'
    [[ -f "$deps" && ! -L "$deps" ]] || both probe_unavailable '请先准备 Linux 版 CE 的运行依赖'
    for item in cc dpkg-deb sha256sum tar timeout od xargs; do
        command -v "$item" >/dev/null || both probe_unavailable "研究环境缺少 $item"
    done
    scratch=$(mktemp -d /tmp/agentos-ce-lab.XXXXXXXX) || both check_failed '无法创建临时目录'
    trap 'rm -rf -- "$scratch"' EXIT
    # dpkg-deb restores the archive root mode (often 0755). Keep the enclosing
    # mktemp directory private even while extracting packages.
    mkdir -- "$scratch/payload"
    cd -- "$scratch/payload"
    export TMPDIR="$scratch"
    ulimit -c 0
    # Copy before verification. No postinst hooks, symlink substitutions after
    # hashing, system installs, capabilities or writes to the research assets.
    cp -- "$ce" ce.deb && cp -- "$deps" deps.tar ||
        both check_failed '无法暂存 CE 和依赖包'
    printf '%s  ce.deb\n%s  deps.tar\n' \
        767d0688128ab022d3029b13f22151b76e8677ca76a6244efc3b287f01de0770 "$deps_sha" |
        sha256sum -c --status - || both check_failed 'CE 或依赖包 SHA-256 校验失败，已停止'
    mkdir archives private
    tar -xf deps.tar -C archives || both check_failed '无法展开 Debian 依赖'
    for item in ce.deb archives/*.deb; do
        dpkg-deb -x "$item" . || both check_failed '无法提取 Linux 版 CE 和依赖'
    done
    lib="$PWD/usr/lib/x86_64-linux-gnu"
    printf '<fontconfig><dir>%s</dir><cachedir>%s</cachedir></fontconfig>\n' \
        "$PWD/usr/share/fonts" "$PWD/private/fonts" > private/fonts.conf
    build_guard
    guarded H > help.log 2>&1 || status=$?
    [[ $status != 77 ]] || both permission_required '无法建立 Linux 隔离环境，未启动 CE'
    if draw G '661 367' && draw T '720 640'; then
        printf 'ce-community\tready\tCE 1.3.1 主窗口和教程首页已离屏绘制，未选择进程\n'
    else
        printf 'ce-community\tcheck_failed\t未能验证 CE 1.3.1 主窗口及教程首页的两帧画面\n'
    fi
    if [[ $status == 0 ]] &&
        printf '%s  help.log\n' b91201f1c9946eb17efedcae0bc0c5f45f969a940f20feb60398ba81568c1d74 | sha256sum -c --status - &&
        guarded C > cart.log 2>&1 &&
        [[ $(cat cart.log) == 'CE_LAB slots=64 counts=8,3,1,1 sole=0 cart_cents=5563' ]]; then
        printf 'cescan\tready\t帮助页通过，64 个合成槽位，候选 8→3→1→1，唯一槽 0，购物车 5563 分\n'
    else
        printf 'cescan\tcheck_failed\t命令帮助、四轮合成筛选或购物车金额核对失败\n'
    fi
}
