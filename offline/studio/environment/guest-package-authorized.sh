#!/bin/sh
# Embedded by Studio. Arguments are derived from a reviewed, authenticated
# in-memory catalog plan. Keep this interface narrower than a shell command.
set -eu
test "$#" -ge 3
plan_id=$1
family=$2
shift 2
case "$plan_id" in ''|*[!0-9-]*) exit 64;; esac
test "$(id -u)" = 0
test "$#" -le 128
case "$family" in
    apt) grep -Eq '^ID="?debian"?$' /etc/os-release ;;
    dnf) grep -Eq '^ID="?fedora"?$' /etc/os-release ;;
    *) exit 64 ;;
esac
for pin do
    case "$pin" in ''|-*|*[!A-Za-z0-9:.=+_~-]*) exit 64;; esac
    case "$family:$pin" in
        apt:?*=?*|dnf:?*-?*.?*) ;;
        *) exit 64 ;;
    esac
done
printf 'AGENTOS_APPROVED_PLAN=%s executor_uid=%s\n' "$plan_id" "$(id -u)"
case "$family" in
    apt)
        exec /usr/bin/timeout --kill-after=15s 600s /usr/bin/apt-get \
            -o APT::Get::AllowUnauthenticated=false \
            -o Acquire::AllowInsecureRepositories=false \
            --no-remove --no-upgrade --no-install-recommends --yes install -- "$@"
        ;;
    dnf)
        exec /usr/bin/timeout --kill-after=15s 600s /usr/bin/dnf \
            '--disablerepo=*' --enablerepo=fedora --enablerepo=updates \
            --setopt=gpgcheck=1 --setopt=install_weak_deps=False \
            --color=never --assumeyes install -- "$@"
        ;;
esac
