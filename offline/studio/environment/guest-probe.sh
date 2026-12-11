#!/bin/sh
# Fixed read-only probe. No caller input is interpolated into this script.
export LANG=C LC_ALL=C

row() {
    printf '%s\t%s\t' "$1" "$2"
    printf '%s' "$3" | tr '\n\t' '   ' | cut -c 1-350
    printf '\n'
}
has() {
    command -v "$1" >/dev/null 2>&1
}
run() {
    component=$1
    shift
    if ! has "$1"; then row "$component" missing "$1 not installed"; return; fi
    if ! has timeout; then row "$component" check_failed "timeout not installed"; return; fi
    line=$(timeout -k 1s 2s "$@" 2>&1)
    code=$?
    first=$(printf '%s\n' "$line" | head -n 1)
    case "$code" in
        0) row "$component" ready "$first" ;;
        124|137) row "$component" check_failed "$1 version probe timed out" ;;
        *) row "$component" check_failed "${first:-$1 version probe exited with status $code without output}" ;;
    esac
}
first_tool() {
    component=$1
    shift
    for candidate in "$@"; do
        if has "$candidate"; then run "$component" "$candidate" --version; return; fi
    done
    row "$component" missing "tool not installed"
}
presence() {
    if test -r "$2"; then row "$1" ready "$3"; else row "$1" optional "$3 not detected or not readable"; fi
}

os_name=$(sed -n 's/^PRETTY_NAME=//p' /etc/os-release 2>/dev/null | head -n 1 | tr -d '"')
if test -n "$os_name"; then row wsl-distro ready "$os_name ($(uname -m))"
else row wsl-distro check_failed "os-release unavailable"; fi
row kernel ready "$(uname -r)"
row uid ready "$(id -u)"
run glibc ldd --version
if has apt-get; then run package-manager apt-get --version
elif has dnf; then run package-manager dnf --version
else row package-manager optional "apt and dnf not detected"; fi
row guest-disk ready "$(df -Pk / | tail -n 1 | awk '{printf "%.1f GiB", $4 / 1048576}')"
if test "$(cat /proc/1/comm 2>/dev/null)" = systemd; then run systemd systemctl --version
else row systemd optional "systemd is not PID 1"; fi
if has busctl && has timeout && timeout -k 1s 2s busctl --user --no-pager --list >/dev/null 2>&1; then
    row dbus ready "user D-Bus responds"
else row dbus optional "user D-Bus inaccessible in current session"; fi

run rust rustc --version
run cargo cargo --version
run rustup rustup --version
if has rustup && has timeout; then
    targets=$(timeout -k 1s 2s rustup target list --installed 2>/dev/null)
    if test "$?" -eq 0; then
        row rust-targets ready "$targets"
    else row rust-targets check_failed "rustup target list failed"; fi
elif has rustc && has timeout; then
    host=$(timeout -k 1s 2s rustc -vV 2>/dev/null | sed -n 's/^host: //p')
    if test -n "$host"; then row rust-targets ready "$host (distribution rustc)"
    else row rust-targets missing "compiler target unavailable"; fi
else row rust-targets missing "Rust compiler not installed"; fi
first_tool cc cc gcc clang
run clang clang --version
first_tool llvm llvm-config llvm-objdump
run cmake cmake --version
first_tool pkg-config pkg-config pkgconf
run python python3 --version
run node node --version
run npm npm --version
run pnpm pnpm --version
run java javac -version
run maven mvn -B -version
run git git --version
run docker-cli docker --version
run compose docker compose version --short
if test "$1" = mall; then
    mall_docker() {
        timeout -k 1s 8s env -u DOCKER_CONTEXT -u DOCKER_HOST -u DOCKER_TLS \
            -u DOCKER_TLS_VERIFY -u DOCKER_CERT_PATH -u DOCKER_API_VERSION \
            /usr/bin/docker --host=unix:///run/agentos-mall/docker.sock \
            --config /run/agentos-mall/docker-cli "$@"
    }
    marker=$(cat /opt/agentos-mall/dedicated-distro 2>/dev/null)
    if test "$marker" = AgentOS-Mall-Lab; then
        row mall-identity ready "$marker"
    fi
    if test "$marker" != AgentOS-Mall-Lab; then
        row mall-docker incompatible "专用发行版标记未通过核对"
        row mall-compose manual_action "先核对 Mall 专用发行版"
    elif ! test -x /usr/bin/docker || ! has timeout; then
        row mall-docker missing "专用环境的 Docker CLI 或超时工具缺失"
        row mall-compose missing "专用环境的 Docker CLI 或超时工具缺失"
    else
        compose_version=$(mall_docker compose version --short 2>/dev/null)
        if test "$?" -eq 0 && test -n "$compose_version"; then
            row mall-compose ready "$compose_version"
        else row mall-compose missing "未检测到可运行的 Compose 命令"; fi
        if ! test -S /run/agentos-mall/docker.sock; then
            row mall-docker manual_action "Mall 专用套接字不可见"
        else
            identity=$(mall_docker info --format '{{.DockerRootDir}} {{.ServerVersion}}' 2>/dev/null)
            case "$identity" in
                '/var/lib/agentos-mall/docker '*)
                    row mall-docker ready "$(printf '%s' "$identity" | cut -d ' ' -f 2)" ;;
                '') row mall-docker manual_action "专用套接字未在时限内响应，请检查 daemon 和权限" ;;
                *) row mall-docker incompatible "套接字返回非 Mall 的 Docker 数据目录" ;;
            esac
        fi
    fi
    exit 0
fi

run bpftool bpftool version
run bpftrace bpftrace --version
if has pkg-config && pkg-config --exists libbpf 2>/dev/null; then
    run libbpf pkg-config --modversion libbpf
else row libbpf optional "libbpf pkg-config entry not available"; fi
presence btf /sys/kernel/btf/vmlinux "kernel BTF"
if grep -q ' tracefs ' /proc/mounts; then row tracefs ready "mounted"
else row tracefs optional "tracefs not mounted"; fi
if test -r /sys/kernel/tracing/uprobe_events || test -r /sys/kernel/debug/tracing/uprobe_events; then
    row uprobe experimental "kernel interface visible; event creation was not attempted"
else row uprobe optional "interface not readable in this distribution/session"; fi
if test -r /proc/sys/kernel/unprivileged_bpf_disabled; then
    restriction=$(cat /proc/sys/kernel/unprivileged_bpf_disabled)
    case "$restriction" in
        1|2) row bpf-kernel permission_required "unprivileged_bpf_disabled=$restriction; no permission changes made" ;;
        *) row bpf-kernel experimental "unprivileged_bpf_disabled=$restriction; no BPF program loaded" ;;
    esac
else row bpf-kernel check_failed "kernel capability flag unavailable"; fi
run readelf readelf --version
run objdump objdump --version
run gdb gdb --version
run strace strace --version
if has getconf && getconf GNU_LIBC_VERSION >/dev/null 2>&1; then
    row loader experimental "glibc present; LD_PRELOAD was not exercised"
else row loader optional "glibc loader not established"; fi
run frida frida --version
if has pkg-config && pkg-config --exists frida-gum-1.0 2>/dev/null; then
    run frida-gum pkg-config --modversion frida-gum-1.0
else row frida-gum optional "Frida Gum metadata not found"; fi
if has cescan || has cheatengine; then
    row cescan experimental "binary present; not executed"
else row cescan optional "cescan not found on PATH"; fi
if has pkg-config && pkg-config --exists atspi-2 2>/dev/null; then run at-spi pkg-config --modversion atspi-2
else row at-spi optional "AT-SPI development metadata not found"; fi
run pipewire pipewire --version
case "$XDG_SESSION_TYPE" in
    wayland) row wayland ready "Wayland, $WAYLAND_DISPLAY" ;;
    *) if test -n "$WAYLAND_DISPLAY"; then row wayland experimental "$WAYLAND_DISPLAY exported; session not verified"
       else row wayland optional "no Wayland session in this invocation"; fi ;;
esac
if has pkg-config && pkg-config --exists libei-1.0 2>/dev/null; then run libei pkg-config --modversion libei-1.0
else row libei optional "libei pkg-config entry not available"; fi

if test -f /etc/agentos-install; then
    row __managed ready "AgentOS installation marker"
else
    row __managed missing "AgentOS installation marker not found"
    exit 0
fi
if test -x /opt/agentos/current/agentos-core; then
    core_parent=$(readlink /opt/agentos/current)
    row core-binary ready "$(basename "$core_parent")"
else row core-binary missing "AgentOS Core executable missing"; fi
if test -r /var/lib/agentos/journal.sqlite3; then
    sqlite_header=$(head -c 15 /var/lib/agentos/journal.sqlite3)
    if test "$sqlite_header" = 'SQLite format 3'; then
        row sqlite ready "SQLite 3 file header"
        if has sqlite3 && has timeout; then
            integrity=$(timeout -k 1s 2s sqlite3 -batch -readonly -init /dev/null /var/lib/agentos/journal.sqlite3 'PRAGMA quick_check(1);' 2>/dev/null)
            if test "$integrity" = ok; then
                row runtime-health ready "SQLite quick_check passed under UID $(id -u)"
            else row runtime-health check_failed "SQLite read-only quick_check failed"; fi
        else row runtime-health manual_action "Use authenticated Runtime health for integrity checks"; fi
    else
        row sqlite incompatible "SQLite 3 header not found"
        row runtime-health check_failed "Runtime database header does not match SQLite"
    fi
else
    row sqlite manual_action "runtime journal was not found or is not readable by the default user"
    row runtime-health manual_action "Run Runtime health using the managed account"
fi
if test -r /etc/agentos-install && test -x /opt/agentos/current && test -w /var/lib/agentos && test "$(id -u)" != 0; then
    row local-files ready "unprivileged user permissions verified"
else row local-files permission_required "current default user lacks managed Runtime permissions"; fi

browser=/opt/agentos-browser
node=$browser/node-v24.20.0-linux-x64/bin/node
chrome=
for candidate in "$browser"/chromium/chromium_headless_shell-*/chrome-linux64/headless_shell \
                 "$browser"/chromium/chromium_headless_shell-*/chrome-headless-shell-linux64/chrome-headless-shell; do
    if test -x "$candidate"; then chrome=$candidate; break; fi
done
run browser-node "$node" --version
if test -x "$node" && test -f "$browser/npm/node_modules/playwright/package.json"; then
    run playwright "$node" "$browser/npm/node_modules/playwright/cli.js" --version
else row playwright missing "pinned Playwright package not installed"; fi
if test -n "$chrome"; then
    run chromium "$chrome" --version
    libraries=$(ldd "$chrome" 2>/dev/null)
    if test "$?" -ne 0; then row chromium-libs check_failed "unable to inspect Chromium linker dependencies"
    elif printf '%s\n' "$libraries" | grep -q 'not found'; then row chromium-libs missing "one or more Chromium shared libraries missing"
    else row chromium-libs ready "dynamic linker resolved dependencies"; fi
else
    row chromium missing "pinned Chromium Headless Shell not installed"
    row chromium-libs manual_action "install Chromium before checking dependencies"
fi
if has fc-list && fc-list :lang=zh family | grep -q .; then row chinese-font ready "Chinese-capable fonts indexed by Fontconfig"
else row chinese-font missing "no indexed Chinese font"; fi
if test -x "$node" && test -x "$chrome" && test -f "$browser/npm/node_modules/playwright/package.json"; then
    row browser-pack ready "AgentOS browser artifacts present"
else row browser-pack missing "one or more AgentOS browser artifacts missing"; fi
if test -w /tmp && test -x /tmp; then
    row browser-file-io experimental "temporary directory is writable; no browser file transfer was initiated"
else row browser-file-io permission_required "browser scratch directory is not writable"; fi
