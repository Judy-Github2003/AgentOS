#!/usr/bin/env bash
# Run from Fedora after provisioning the two lab projects, the dependency cache, and Chromium.
set -euo pipefail
umask 077
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
. scripts/p1-build.sh
data=$HOME/.local/share/agentos-discovery-lab
export AGENTOS_P1_STATE=${AGENTOS_P1_STATE:-$data/p1-state}
export AGENTOS_P1_RUNTIME=$data/p1-build/runtime/debug/agentos-business-runtime
export AGENTOS_P1_DISCOVERY=$repo/scripts/p1-discovery.sh
: "${AGENTOS_P1_BROWSER:?set the lab Playwright and Chromium installation}"
mkdir -p "$AGENTOS_P1_STATE"
python3 adapters/dolibarr-p1/generate.py --check
cargo build --locked --manifest-path runtime/Cargo.toml --target-dir "$data/p1-build/runtime"
cargo build --locked --manifest-path adapters/odoo-p1/Cargo.toml --target-dir "$data/p1-build/odoo"
cargo build --locked --manifest-path adapters/dolibarr-p1/Cargo.toml --target-dir "$data/p1-dolibarr/build"
for instance in odoo-p1 dolibarr-p1; do
  export AGENTOS_P1_INSTANCE=$instance AGENTOS_P1_ROLE=reader
  case "$instance" in
    odoo-p1) export AGENTOS_P1_ADAPTER=$data/p1-build/odoo/debug/agentos-p1-odoo ;;
    dolibarr-p1) export AGENTOS_P1_ADAPTER=$data/p1-dolibarr/build/debug/agentos-p1-dolibarr ;;
  esac
  bash scripts/p1-discovery.sh inventory "$instance"
  python3 - <<'PY'
import json, os, subprocess
reply=subprocess.check_output([os.environ["AGENTOS_P1_RUNTIME"],"--jsonl"],
    input='{"tool":"erp.capabilities"}\n',text=True)
assert json.loads(reply)["ok"],"Cannot open the local ledger and read ERP capabilities"
PY
  python3 tests/p1_gateway.py "$instance"
  bash scripts/p1-discovery.sh certify "$instance"
  python3 tests/p1_release.py "$instance"
  python3 discovery/p1_handbook.py "$instance"
done
