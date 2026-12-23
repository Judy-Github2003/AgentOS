#!/usr/bin/env bash
set -euo pipefail
umask 077
src=$(cd -- "$(dirname -- "$0")" && pwd)
base="$HOME/.local/share/agentos-discovery-lab"
. "$base/lab-env.sh"
[[ "$DOCKER_HOST" == "unix://$base/run/docker.sock" ]]
work="$base/p1-odoo"
mkdir -p "$work/private" "$work/confirmation-locks"
test ! -f "$work/init.sql" || chmod u+w "$work/init.sql"
cp "$src/compose.yaml" "$src/init.sql" "$work/"
cd "$work"
python3 - <<'PY'
import json,secrets
from pathlib import Path
for f in ['pg-bootstrap','odoo-db']:
 p=Path('private')/f
 if not p.exists():
  with p.open('x') as out: print(secrets.token_urlsafe(32),file=out)
for role in ['admin','reader','buyer','approver']:
 p=Path('private')/(role+'.json')
 if not p.exists():
  with p.open('x') as out: json.dump({'login':'p1.'+role+'@example.invalid','password':secrets.token_urlsafe(32)},out)
PY
chmod 0444 private/pg-bootstrap private/odoo-db init.sql
docker compose config --format json > reviewed.json
python3 - <<'PY'
import json
c=json.load(open('reviewed.json')); assert c['name']=='agentos-p1-odoo'
s=c['services']; assert set(s)=={'odoo','db'} and not s['db'].get('ports')
p,=s['odoo']['ports']; assert (p['host_ip'],p['published'])==('127.0.0.1','18189')
for v in s.values():
 assert '@sha256:' in v['image'] and v['mem_limit'] and v['pids_limit'] and not v.get('privileged')
 for vol in v['volumes']:
  assert vol['type']=='volume' or vol['read_only'] and vol['source'].endswith('/p1-odoo/init.sql')
print('Approved loopback P1 project, dedicated DB/volumes and pinned images')
PY
docker compose up -d db
for n in {1..40}; do
 if docker compose exec -T db pg_isready -h 127.0.0.1 -U postgres >/dev/null 2>&1; then break; fi
 sleep 2
done
docker compose exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d postgres -f /docker-entrypoint-initdb.d/01-lab.sql >/dev/null
if [[ ! -f initialized ]]; then
 docker compose run --no-deps --rm -T odoo odoo -d agentos_p1 -i purchase --without-demo=all --stop-after-init --no-http --max-cron-threads=0 > init.log 2>&1
 # Bootstrap identities on the private test database. Feed credentials through stdin only.
 python3 "$src/accounts.py" "$work/private" | docker compose run --no-deps --rm -T odoo odoo shell -d agentos_p1 --no-http > accounts.log 2>&1
 grep -q 'P1_ACCOUNTS_READY' accounts.log
 touch initialized
fi
docker compose up -d odoo
for n in {1..75}; do
 if curl --noproxy '*' -fsS -o /dev/null 'http://127.0.0.1:18189/web/login?db=agentos_p1' 2>/dev/null; then
   printf 'Odoo P1 ready at 127.0.0.1:18189\n'; exit 0
 fi
 sleep 2
done
exit 1
