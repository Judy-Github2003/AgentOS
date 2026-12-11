#!/usr/bin/env bash
set -euo pipefail
umask 077
repo=$(cd "$(dirname "$0")/.." && pwd)
lab=$HOME/.local/share/agentos-discovery-lab
export AGENTOS_P1_INSTANCE=${1:?instance} AGENTOS_P1_ROLE=${2:?reader, buyer, or approver}
shift 2
case "$AGENTOS_P1_ROLE" in reader|buyer|approver) ;; *) exit 2 ;; esac
case "$AGENTOS_P1_INSTANCE" in
  odoo-p1) export AGENTOS_P1_ADAPTER="$lab/p1-build/odoo/debug/agentos-p1-odoo" ;;
  dolibarr-p1) export AGENTOS_P1_ADAPTER="$lab/p1-dolibarr/build/debug/agentos-p1-dolibarr" ;;
  *) exit 2 ;;
esac
unset AGENTOS_P1_ENROLLMENT
export AGENTOS_P1_STATE=${AGENTOS_P1_STATE:-$lab/p1-state}
export AGENTOS_P1_DISCOVERY="$repo/scripts/p1-discovery.sh"
export AGENTOS_P1_RUNTIME=$lab/p1-build/runtime/debug/agentos-business-runtime
mkdir -p "$AGENTOS_P1_STATE"
bash "$AGENTOS_P1_DISCOVERY" inventory "$AGENTOS_P1_INSTANCE" >&2
exec "$AGENTOS_P1_RUNTIME" "$@"
