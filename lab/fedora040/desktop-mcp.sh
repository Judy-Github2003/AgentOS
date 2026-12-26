#!/usr/bin/bash
set -euo pipefail
umask 077
cd -- "$(dirname -- "$0")"
if [[ "$#" != 1 || ( "$1" != "calculator" && "$1" != "editor" ) ]]; then
    echo "Usage: desktop-mcp.sh calculator|editor" >&2
    exit 2
fi
base=$(<runtime/agentos-040-base)
source "$base/env.sh"
export PYTHONPATH="$PWD:$PWD/runtime${PYTHONPATH:+:$PYTHONPATH}"
exec python3 -B run_desktop.py "$1"
