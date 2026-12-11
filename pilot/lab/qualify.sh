#!/bin/bash
# Runs the original P1 integration suite with pilot-local receipts and a distinct ledger.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
lab=$HOME/.local/share/agentos-discovery-lab
source "$lab/lab-env.sh"
export AGENTOS_P1_BROWSER=${AGENTOS_P1_BROWSER:-$HOME/agentos-p0-browser.XsMhit}
export AGENTOS_P1_EVIDENCE="$PWD/pilot/receipts/p1"
export AGENTOS_P1_STATE="$HOME/.local/share/agentos-pilot-build/p1-ledger"
export AGENTOS_P1_RUNTIME="$lab/p1-build/runtime/debug/agentos-business-runtime"
mkdir -p "$AGENTOS_P1_EVIDENCE" "$AGENTOS_P1_STATE"
chmod 700 "$AGENTOS_P1_STATE"
for instance in odoo-p1 dolibarr-p1; do
  case "$instance" in
    odoo-p1) export AGENTOS_P1_ADAPTER="$lab/p1-build/odoo/debug/agentos-p1-odoo";;
    dolibarr-p1) export AGENTOS_P1_ADAPTER="$lab/p1-dolibarr/build/debug/agentos-p1-dolibarr";;
  esac
  bash scripts/p1-discovery.sh inventory "$instance"
  printf '%s\n' '{"tool":"erp.capabilities"}' | bash pilot/lab/p1-peer.sh "$instance" reader >/dev/null
  python3 - "$instance" <<'PY'
import os,sys
from pathlib import Path
sys.path.insert(0,str(Path("tests").resolve()))
import p1_gateway
p1_gateway.OUT=Path(os.environ["AGENTOS_P1_EVIDENCE"])
atomic=p1_gateway.atomic
def scoped(path, data):
    if path.name=="gateway-shape-fixture.json":
        path=p1_gateway.OUT/path.name
    atomic(path,data)
p1_gateway.atomic=scoped
p1_gateway.run(sys.argv[1])
PY
  bash scripts/p1-discovery.sh certify "$instance"
done
