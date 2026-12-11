#!/usr/bin/env bash
set -euo pipefail

runtime=/opt/agentos-mall
socket=/run/agentos-mall/docker.sock
pidfile=/run/agentos-mall/docker.pid
data=/var/lib/agentos-mall/docker
config=/run/agentos-mall/docker-cli

# The installer creates this file exclusively inside AgentOS-Mall-Lab.
[[ -f "$runtime/dedicated-distro" ]] || { echo 'Dedicated Mall distro required.' >&2; exit 1; }
[[ $(cat "$runtime/dedicated-distro") == 'AgentOS-Mall-Lab' ]] || exit 1
install -d -m 0700 "$runtime/evidence" /run/agentos-mall "$data" "$config"
unset DOCKER_CONTEXT DOCKER_HOST DOCKER_TLS DOCKER_TLS_VERIFY DOCKER_CERT_PATH
client=(docker --host "unix://$socket" --config "$config")

if [[ "${1:-}" == "start" ]]; then
    if ! "${client[@]}" info >/dev/null 2>&1; then
        printf '{"max-concurrent-downloads":8}\n' > /run/agentos-mall/dockerd.json
        if [[ -n "${2:-}" ]]; then
            export HTTP_PROXY="$2" HTTPS_PROXY="$2" NO_PROXY="localhost,127.0.0.1"
        fi
        nohup dockerd \
            --config-file=/run/agentos-mall/dockerd.json \
            --host="unix://$socket" \
            --exec-root=/run/agentos-mall/exec \
            --data-root="$data" \
            --iptables=false \
            --ip6tables=false \
            --ip-forward=false \
            --bridge=none \
            --default-address-pool base=172.31.232.0/21,size=27 \
            --pidfile="$pidfile" \
            >>"$runtime/evidence/dockerd.log" 2>&1 </dev/null &
        for ((attempt=0; attempt<25; attempt++)); do
            if "${client[@]}" info >/dev/null 2>&1; then break; fi
            sleep 1
        done
    fi
    "${client[@]}" info --format '{{.DockerRootDir}} {{.ServerVersion}}'
else
    actual=$("${client[@]}" info --format '{{.DockerRootDir}}')
    [[ "$actual" == "$data" ]] || { echo 'Unexpected Docker data root.' >&2; exit 1; }
    exec "${client[@]}" "$@"
fi
