#!/usr/bin/bash
# Optional system dependency step. Application deployment stays entirely unprivileged.
set -euo pipefail

usage() { echo 'Usage: bash lab/fedora040/prepare-system.sh [--check|--plan|--install]'; }
platform_ok() {
    (( EUID != 0 )) || { echo 'Please use an ordinary account, without sudo.' >&2; return 2; }
    [[ -r /etc/os-release ]] &&
        grep -Eq '^ID="?fedora"?$' /etc/os-release &&
        grep -Eq '^VERSION_ID="?45"?$' /etc/os-release ||
        { echo 'This native dependency step requires Fedora 45.' >&2; return 2; }
    /usr/bin/rpm -q --quiet rpm ||
        { echo 'Cannot verify the system RPM database.' >&2; return 2; }
}

# Package names are fixed, never sourced from user input or RPM output.
package_present() { /usr/bin/rpm -q --quiet "$1"; }
usable_program() { [[ -x "$1" && ! -d "$1" ]]; }
native_import() { /usr/bin/python3 -I -B -c "$1" >/dev/null 2>&1; }
rust_tool() {
    local version
    version=$("$1" --version 2>/dev/null) || return 1
    [[ "$version" =~ ^(cargo|rustc)[[:space:]]+([0-9]+)\.([0-9]+)\. ]] || return 1
    (( BASH_REMATCH[2] > 1 || (BASH_REMATCH[2] == 1 && BASH_REMATCH[3] >= 85) ))
}
record_problem() {
    local pkg=$1 reason=$2
    if package_present "$pkg"; then
        printf 'BROKEN  %s (%s)\n' "$pkg" "$reason"
        broken+=("$pkg")
    elif [[ ! -v "listed[$pkg]" ]]; then
        printf 'MISSING %s (%s)\n' "$pkg" "$reason"
        missing+=("$pkg")
        listed[$pkg]=1
    fi
}
require_program() {
    usable_program "$2" || record_problem "$1" "$2"
}
require_import() {
    if ! usable_program /usr/bin/python3; then
        if ! package_present "$1"; then record_problem "$1" "$2"; fi
    elif ! native_import "$3"; then
        record_problem "$1" "$2"
    fi
}
check_system() {
    missing=()
    broken=()
    listed=()
    rust_tool /usr/bin/rustc || record_problem rust 'rustc >= 1.85'
    rust_tool /usr/bin/cargo || record_problem cargo 'cargo >= 1.85'
    require_program gcc /usr/bin/cc
    local libc="glibc-devel.$(uname -m)"
    package_present "$libc" || record_problem "$libc" 'native link files'
    require_program python3 /usr/bin/python3
    require_program xorg-x11-server-Xvfb /usr/bin/Xvfb
    require_program xorg-x11-xauth /usr/bin/xauth
    require_program xdotool /usr/bin/xdotool
    require_program openbox /usr/bin/openbox
    require_program dbus-daemon /usr/bin/dbus-daemon
    require_program glib2 /usr/bin/gdbus
    require_program at-spi2-core /usr/libexec/at-spi-bus-launcher
    require_program at-spi2-core /usr/libexec/at-spi2-registryd
    require_program gnome-calculator /usr/bin/gnome-calculator
    require_program gnome-text-editor /usr/bin/gnome-text-editor
    require_import python3-gobject 'GI with GLibUnix' \
        'import gi; gi.require_version("GLibUnix", "2.0"); from gi.repository import GLibUnix'
    require_import python3-pyatspi 'AT-SPI Python bindings' 'import pyatspi'
    require_import python3-jsonschema 'JSON Schema 2020-12' 'from jsonschema import Draft202012Validator'
    require_import python3-mcp 'MCP SDK 1.x stdio' \
        'from importlib.metadata import version; from mcp.server import Server; from mcp.server.stdio import stdio_server; assert version("mcp").startswith("1.")'
    printf 'CHECK missing=%d broken=%d\n' "${#missing[@]}" "${#broken[@]}"
}
system_update_marker() {
    [[ -e /system-update || -L /system-update || -e /etc/system-update || -L /etc/system-update ]]
}
offline_status() {
    LC_ALL=C /usr/bin/dnf offline status
}
offline_clear() {
    if system_update_marker; then
        echo 'BLOCKED A system update marker is present. Leave the pending update untouched.' >&2
        return 5
    fi
    local lines stdout stderr result=0
    # Preserve channels without writing a transaction, its command line, or any user data to disk.
    lines=$(
        { offline_status 2>&1 1>&3 | sed 's/^/err /'; } 3> >(sed 's/^/out /')
    ) || result=$?
    stdout=$(sed -n 's/^out //p' <<< "$lines")
    stderr=$(sed -n 's/^err //p' <<< "$lines")
    if [[ "$stdout $stderr" == *'The system has been modified since the offline transaction was prepared.'* &&
          "$stdout $stderr" == *'The offline transaction initiated by the following command is no longer valid:'* ]]; then
        echo 'STALE DNF reports an invalid offline plan. It will not be changed.'
        return 0
    fi
    local empty='^[[:space:]]*(No offline transaction (is )?(stored|scheduled|pending|prepared|found)|There is no offline transaction( stored| scheduled| pending| prepared)?)[.!]?[[:space:]]*$'
    if (( result == 0 )) && ! has_offline_state &&
       { [[ -z "$stderr" && ( -z "$stdout" || "$stdout" =~ $empty ) ]] ||
         [[ -z "$stdout" && "$stderr" =~ $empty ]]; }; then
        return 0
    fi
    echo "BLOCKED Pending or unknown offline transaction (status $result). Review 'dnf offline status' before installing." >&2
    return 5
}
has_offline_state() {
    local dir=/usr/lib/sysimage/libdnf5/offline
    [[ -L "$dir" || ( -d "$dir" && ( ! -r "$dir" || ! -x "$dir" ) ) ||
       -e "$dir/offline-transaction-state.toml" || -e "$dir/transaction.json" ]]
}
install_packages() {
    /usr/bin/sudo -- /usr/bin/dnf "$@"
}
main() {
    local mode=${1:---check}
    if (( $# > 1 )); then usage >&2; return 2; fi
    case "$mode" in
        -h|--help) usage; return 0 ;;
        --check|--plan|--install) ;;
        *) usage >&2; return 2 ;;
    esac
    export PATH=/usr/bin:/bin LC_ALL=C.UTF-8
    unset PYTHONPATH PYTHONHOME LD_LIBRARY_PATH LD_PRELOAD GI_TYPELIB_PATH DISPLAY WAYLAND_DISPLAY
    local -a missing broken
    local -A listed
    platform_ok || return $?
    check_system
    if (( ${#broken[@]} )); then
        echo 'Installed packages failed capability checks. No automatic repair or reinstallation.' >&2
        return 4
    fi
    if (( ! ${#missing[@]} )); then
        echo 'READY No installation needed.'
        return 0
    fi
    if [[ "$mode" == --check ]]; then return 3; fi
    offline_clear || return $?
    local -a args=(--repo=fedora --setopt=install_weak_deps=False
                   --setopt=fedora.gpgcheck=True --setopt=fedora.skip_if_unavailable=False
                   --assumeyes install "${missing[@]}")
    printf 'PLAN sudo -- /usr/bin/dnf'
    printf ' %q' "${args[@]}"
    printf '\n'
    if [[ "$mode" == --plan ]]; then return 0; fi
    local status=0
    install_packages "${args[@]}" || status=$?
    echo 'RECHECK'
    check_system
    if (( status )); then
        printf 'DNF transaction failed with status %d. Check access and package availability in the official fedora base repository. No fallback or retry.\n' "$status" >&2
        return 1
    fi
    if (( ${#broken[@]} )); then return 4; fi
    if (( ${#missing[@]} )); then return 3; fi
    echo 'READY System dependencies verified.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then main "$@"; fi
