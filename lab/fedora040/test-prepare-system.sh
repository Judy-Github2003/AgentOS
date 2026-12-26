#!/usr/bin/bash
# Offline policy regression tests. All package, Python, DNF, and sudo interactions are mocked.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
source "$here/prepare-system.sh"
out=$(mktemp)
trap 'rm -f -- "$out"' EXIT
passed=0
expected_args='--repo=fedora --setopt=install_weak_deps=False --setopt=fedora.gpgcheck=True --setopt=fedora.skip_if_unavailable=False --assumeyes install xdotool at-spi2-core python3-mcp'

platform_ok() { return 0; }
rust_tool() { return 0; }
package_present() { [[ "$1" == glibc-devel.* || "$model" == broken ]]; }
usable_program() {
    if [[ "$model" == ready ]]; then return 0; fi
    [[ "$1" != /usr/bin/xdotool && "$1" != /usr/libexec/at-spi* ]]
}
native_import() { [[ "$model" == ready || "$1" != *mcp.server* ]]; }
system_update_marker() { [[ "$plan" == marker ]]; }
has_offline_state() { [[ "$plan" == state || "$plan" == stale ]]; }
offline_status() {
    case "$plan" in
        none|state|marker) echo 'No offline transaction is stored.' ;;
        blank) return 0 ;;
        stderr) echo 'No offline transaction is stored.' >&2 ;;
        stale)
            echo 'The system has been modified since the offline transaction was prepared.' >&2
            echo 'The offline transaction initiated by the following command is no longer valid:'
            echo 'DoNotExpose'
            return 1 ;;
        pending) echo 'Offline transaction downloaded. Ready for reboot.' ;;
        unknown) return 1 ;;
        warning) echo 'No offline transaction is stored.'; echo 'Unknown change' >&2 ;;
        *) return 99 ;;
    esac
}
install_packages() {
    ((calls+=1))
    actual_args=$*
    if [[ "$model" == fail ]]; then return 21; fi
    if [[ "$model" != skip ]]; then model=ready; fi
}
fail_test() {
    echo "FAIL $case_name: $1" >&2
    exit 1
}
one_check() {
    local model=$1 plan=$2 mode=$3 expected=$4 expected_calls=$5 calls=0 status=0 actual_args=''
    local case_name="$model $plan $mode"
    main "$mode" >"$out" 2>&1 || status=$?
    [[ "$expected" == "$status" ]] || fail_test "exit=$status, expected=$expected"
    [[ "$calls" == "$expected_calls" ]] || fail_test "transactions=$calls, expected=$expected_calls"
    if grep -qF 'DoNotExpose' "$out"; then fail_test 'offline command leaked'; fi
    if [[ "$calls" == 1 ]]; then
        [[ "$actual_args" == "$expected_args" ]] || fail_test 'unexpected DNF command'
        grep -qx 'RECHECK' "$out" || fail_test 'did not recheck after install'
        if [[ "$model" == ready ]]; then
            main --install >"$out" 2>&1 || fail_test 'second install failed'
            [[ "$calls" == 1 ]] || fail_test 'second install repeated the transaction'
        fi
    elif [[ "$mode" == --plan && "$status" == 0 ]]; then
        grep -Fxq "PLAN sudo -- /usr/bin/dnf $expected_args" "$out" || fail_test 'invalid plan'
    elif grep -q '^PLAN ' "$out"; then
        fail_test 'unexpected installation plan'
    fi
    ((passed+=1))
    echo "PASS $case_name exit=$status mock_transactions=$calls"
}

one_check ready none --check 0 0
one_check ready none --install 0 0
one_check broken none --install 4 0
one_check missing none --check 3 0
one_check missing none --plan 0 0
one_check missing none --install 0 1
one_check missing blank --install 0 1
one_check missing stderr --install 0 1
one_check missing stale --install 0 1
one_check missing pending --install 5 0
one_check missing unknown --install 5 0
one_check missing warning --install 5 0
one_check missing marker --install 5 0
one_check missing state --install 5 0
one_check fail none --install 1 1
one_check skip none --install 3 1
one_check missing unknown --plan 5 0
one_check missing none --bogus 2 0
echo "PASS $passed offline tests, no package operations performed."
