#!/usr/bin/env bash
# Boot the exact deliverable in a disconnected container and exercise its updater.
set -euo pipefail
checks=$(cd "$(dirname "$0")" && pwd)
archive=$(realpath "${1:?rootfs tar.gz}")
update=$(realpath "${2:?update Linux directory}")
tag=agentos-core-offline-qa:$(date +%s)-$$
docker import "$archive" "$tag" >/dev/null
trap 'docker image rm "$tag" >/dev/null' EXIT
docker run --rm --network none -v "$update:/update:ro" -v "$checks/fail-after-switch.sh:/qa-postcheck:ro" "$tag" sh -ec '
    test -f /etc/agentos-install
    for tool in gcc rustc cargo node npm Xorg chromium wine; do
        if command -v "$tool" >/dev/null 2>&1; then exit 1; fi
    done
    apt-get -qq -o APT::Update::Error-Mode=any update
    apt-get -yq --reinstall --no-install-recommends install ca-certificates >/dev/null
    health() { runuser -u agentos -- /opt/agentos/current/agentos-core --health; }
    call() { printf "%s\n" "$1" | runuser -u agentos -- /opt/agentos/current/agentos-core --jsonl; }
    health
    record=$(call "{\"tool\":\"journal.append\",\"arguments\":{\"operation_id\":\"qa\",\"note\":\"offline\"}}")
    test "$(echo "$record" | python3 -c "import json,sys;print(json.load(sys.stdin)[\"ok\"])")" = True
    hash=$(sha256sum /update/agentos-core | cut -d " " -f 1)
    /usr/local/sbin/agentos-release update 0.1.1 "$hash" </update/agentos-core
    health | grep -F "\"version\":\"0.1.1\""
    if /usr/local/sbin/agentos-release update 0.1.2 "$hash" </update/agentos-core; then exit 1; fi
    health | grep -F "\"version\":\"0.1.1\""
    hash_bad=$(sha256sum /qa-postcheck | cut -d " " -f 1)
    if /usr/local/sbin/agentos-release update 0.1.3 "$hash_bad" </qa-postcheck; then exit 1; fi
    test -x /opt/agentos/releases/0.1.3/agentos-core
    health | grep -F "\"version\":\"0.1.1\""
    /usr/local/sbin/agentos-release rollback
    health | grep -F "\"version\":\"0.1.0\""
    test "$(call "{\"tool\":\"journal.read\",\"arguments\":{\"operation_id\":\"qa\"}}")" = "$record"
    echo "Offline package reinstall, version switch, failed update and persistent record verified."
'
