#!/usr/bin/env bash
set -euo pipefail
src=$(cd "$(dirname "$0")/.." && pwd)
source "$src/base.lock"
docker pull --platform linux/amd64 "$DEBIAN_IMAGE"
exec python3 "$src/build/fetch_packages.py" "${1:?cache directory}"
