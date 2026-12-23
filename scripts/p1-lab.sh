#!/usr/bin/env bash
# Scope every lifecycle action to the two new P1 Compose projects. Volumes persist.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
case "${1:-}" in
  setup)
    bash "$repo/adapters/odoo-p1/lab/setup.sh"
    bash "$repo/lab/p1-dolibarr/control.sh" setup
    python3 - <<'PY'
import time
import urllib.request
from urllib.error import URLError
from html.parser import HTMLParser
class Login(HTMLParser):
    found=False
    def handle_starttag(self,tag,attrs):
        if tag=="input" and dict(attrs).get("type")=="password":
            self.found=True
opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
for _ in range(90):
    try:
        with opener.open("http://127.0.0.1:18181/",timeout=4) as response:
            page=Login()
            page.feed(response.read(262144).decode("utf-8","replace"))
            if page.found:
                break
    except (OSError,URLError):
        pass
    time.sleep(2)
else:
    raise SystemExit("Dolibarr login form did not become ready")
PY
    bash "$repo/lab/p1-dolibarr/seed.sh" ;;
  start)
    bash "$repo/adapters/odoo-p1/lab/setup.sh"
    bash "$repo/lab/p1-dolibarr/control.sh" start ;;
  stop)
    bash "$repo/lab/p1-dolibarr/control.sh" stop
    bash "$repo/adapters/odoo-p1/lab/stop.sh" ;;
  *) echo 'Usage: p1-lab.sh setup|start|stop' >&2; exit 2 ;;
esac
