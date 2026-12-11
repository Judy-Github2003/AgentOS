#!/usr/bin/env bash
set -eu
umask 077
repo=$(cd "$(dirname "$0")/.." && pwd)
mode=${1:?inventory, certify, or check}
site=${2:?instance}
case "$site" in odoo-p1|dolibarr-p1) ;; *) exit 2 ;; esac
state=${AGENTOS_P1_STATE:?private P1 state directory}
case "$mode" in
inventory)
  browser=${AGENTOS_P1_BROWSER:?set AGENTOS_P1_BROWSER to the lab Playwright installation}
  export PLAYWRIGHT_BROWSERS_PATH=${PLAYWRIGHT_BROWSERS_PATH:-$browser/browser}
  exec "$browser/venv/bin/python" "$repo/discovery/p1_inventory.py" --instance "$site" --state "$state" ;;
certify|check)
  shift 2
  exec python3 "$repo/discovery/p1_registry.py" "$mode" "$site" "$@" ;;
*) exit 2 ;;
esac
