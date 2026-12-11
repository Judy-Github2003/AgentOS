#!/usr/bin/env bash
set -euo pipefail
base="$HOME/.local/share/agentos-discovery-lab"
. "$base/lab-env.sh"
[[ "$DOCKER_HOST" == "unix://$base/run/docker.sock" ]]
cd "$base/p1-odoo"
docker compose -p agentos-p1-odoo stop
docker compose -p agentos-p1-odoo ps -a
