#!/usr/bin/env bash
set -euo pipefail
source "$HOME/.local/share/agentos-discovery-lab/lab-env.sh"
src="$(cd "$(dirname "$0")" && pwd)"
run="$HOME/.local/share/agentos-discovery-lab/p1-dolibarr"
mkdir -p "$run/private"
chmod 700 "$run" "$run/private"
cd "$run"
case "${1:-}" in
  setup)
    cp "$src/compose.yaml" compose.yaml
    python3 - <<'PY'
from pathlib import Path
import secrets
for key in ('db','dbroot','admin'):
    p=Path('private')/key
    if not p.exists():
        with p.open('x') as f:
            f.write(secrets.token_hex(24))
        p.chmod(0o644)  # Secret mounts are read by different container UIDs; parent dir is owner-only.
PY
    docker compose config --format json > compose-reviewed.json
    python3 - <<'PY'
from pathlib import Path
import json
c=json.loads(Path('compose-reviewed.json').read_text())
assert c['name']=='agentos-p1-dolibarr' and set(c['services'])=={'db','web'}
assert not c['services']['db'].get('ports')
p,=c['services']['web']['ports']
assert (p['host_ip'],p['published'],p['target'])==('127.0.0.1','18181',80)
for s in c['services'].values():
    assert '@sha256:' in s['image'] and s['pids_limit'] and s['mem_limit'] and s['cpus']
    assert all(v['type']=='volume' for v in s['volumes'])
print('Reviewed project, pinned images, resource limits, dedicated volumes and loopback port')
PY
    docker compose up -d ;;
  start) docker compose start ;;
  stop) docker compose stop ;;
  *) echo "Usage: control.sh setup|start|stop" >&2; exit 2 ;;
esac
