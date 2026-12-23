#!/usr/bin/env bash
set -euo pipefail
umask 077
source "$HOME/.local/share/agentos-discovery-lab/lab-env.sh"
src="$(cd "$(dirname "$0")" && pwd)"
cd "$b/p1-dolibarr"
exec 9>private/fixture.lock
flock -x 9
ready=0
for _ in $(seq 1 90); do
  if curl --noproxy '*' -fsS --max-time 3 http://127.0.0.1:18181/ 2>/dev/null | grep -F '"DOL_VERSION":"24.0.4"' >/dev/null; then
    ready=1
    break
  fi
  sleep 2
done
if [[ "$ready" != 1 ]]; then
  echo "Dolibarr 24.0.4 login page did not become ready on port 18181." >&2
  exit 1
fi
publish_role_keys() {
  python3 - <<'PY'
from pathlib import Path
import json
roles=json.loads(Path('private/roles.json').read_text())
for name in ('reader','buyer','approver'):
    dest=Path('private')/(name+'.key')
    dest.write_text(roles[name]['key'])
    dest.chmod(0o600)
PY
}
if [[ -f private/fixture.ready && -f "$HOME/agentos-dolibarr-blind-input/login.json" ]]; then
  publish_role_keys
  echo "The dedicated fixture is already provisioned."
  exit 0
fi
python3 - <<'PY'
import json, secrets
from pathlib import Path
p = Path('private/roles.json')
if not p.exists():
    roles = {role: {'password': secrets.token_urlsafe(22),
                    **({'key': secrets.token_hex(24)} if role != 'blind' else {})}
             for role in ('reader', 'buyer', 'approver', 'blind')}
    with p.open('x') as f: json.dump(roles, f)
PY
docker compose cp "$src/seed.php" web:/tmp/agentos-p1-seed.php >/dev/null
docker compose exec -T -u www-data web php /tmp/agentos-p1-seed.php < private/roles.json
python3 - <<'PY'
import json
from pathlib import Path
from os import chmod
role=json.loads(Path('private/roles.json').read_text())['blind']
d=Path.home()/'agentos-dolibarr-blind-input'
d.mkdir(mode=0o700,exist_ok=True)
p=d/'login.json'
p.write_text(json.dumps({'login':'p1blind','password':role['password']}))
chmod(p,0o600)
(d/'juniper-receipt.txt').write_text('AgentOS P1 synthetic purchase receipt. Batch JUNIPER-12.\n')
PY
touch private/fixture.ready
publish_role_keys
