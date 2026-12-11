#!/usr/bin/env bash
# Create a rootfs from a pinned local image and verified local archives.
set -euo pipefail
repo=$(cd "$(dirname "$0")/../.." && pwd)
source "$repo/offline/base.lock"
build=$(realpath "${1:?build cache}")
out=$(realpath -m "${2:?output install bundle}")
mkdir -p "$out/linux" "$out/metadata"
cid=$(docker create --pull never --platform linux/amd64 --network none \
    -v "$repo:/src:ro" -v "$build/debian:/input:ro" -v "$build/payload/0.1.0:/bin-input:ro" \
    "$DEBIAN_IMAGE" /bin/sh /src/offline/build/provision.sh)
trap 'docker rm "$cid" >/dev/null' EXIT
docker start -a "$cid"
test "$(docker inspect -f '{{.State.ExitCode}}' "$cid")" = 0
docker cp "$cid:/usr/share/agentos/packages.tsv" "$out/metadata/packages.tsv"
docker export "$cid" | gzip -n -1 > "$out/linux/rootfs.tar.gz.tmp"
mv "$out/linux/rootfs.tar.gz.tmp" "$out/linux/rootfs.tar.gz"
cp "$repo/offline/base.lock" "$out/metadata/base.lock"
