#!/bin/bash
# Fedora connector for the already qualified, synthetic ERP targets.
set -euo pipefail
umask 077
repo=$(cd "$(dirname "$0")/../.." && pwd)
lab=$HOME/.local/share/agentos-discovery-lab
root=$HOME/.local/share/agentos-pilot-build
source "$lab/lab-env.sh"
export AGENTOS_P1_BROWSER=${AGENTOS_P1_BROWSER:-$HOME/agentos-p0-browser.XsMhit}
export AGENTOS_P1_EVIDENCE="$repo/pilot/receipts/p1"
export AGENTOS_P1_INSTANCE=${1:?instance} AGENTOS_P1_ROLE=${2:?role}
case "$AGENTOS_P1_ROLE" in reader|buyer|approver) ;; *) exit 2;; esac
case "$AGENTOS_P1_INSTANCE" in
  odoo-p1) export AGENTOS_P1_ADAPTER="$lab/p1-build/odoo/debug/agentos-p1-odoo";;
  dolibarr-p1) export AGENTOS_P1_ADAPTER="$lab/p1-dolibarr/build/debug/agentos-p1-dolibarr";;
  *) exit 2;;
esac
unset AGENTOS_P1_ENROLLMENT
export AGENTOS_P1_STATE="$root/p1-ledger" AGENTOS_P1_DISCOVERY="$repo/scripts/p1-discovery.sh"
export AGENTOS_P1_RUNTIME="$lab/p1-build/runtime/debug/agentos-business-runtime"
exec "$AGENTOS_P1_RUNTIME" --jsonl
