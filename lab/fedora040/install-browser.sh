#!/usr/bin/bash
# One pinned runtime can serve successive versioned AgentOS installations.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
prefix="$HOME/.local/share/agentos/browser-runtime-042"
archive=''
offline=()
while (( $# )); do
    case "$1" in
        --prefix) prefix=$2; shift 2 ;;
        --archive) archive=$(realpath -e -- "$2"); shift 2 ;;
        --offline) offline=(--offline); shift ;;
        *) echo 'Usage: install-browser.sh [--prefix NEW_DIRECTORY] [--archive PINNED_ZIP] [--offline]' >&2; exit 2 ;;
    esac
done
(( EUID != 0 )) && [[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Use a non-root Linux x86_64 account.' >&2; exit 2; }
for cmd in /usr/bin/node npm unzip sha256sum; do command -v "$cmd" >/dev/null; done
/usr/bin/node -e 'if (Number(process.versions.node.split(".")[0]) < 20) process.exit(1)'
[[ ! -e "$prefix" && ! -L "$prefix" ]] || { echo 'Choose a fresh destination.' >&2; exit 2; }
prefix=$(realpath -m -- "$prefix")
[[ "$prefix" != *:* && "$prefix" != *$'\n'* ]] || exit 2
if [[ -f "$here/../../SHA256SUMS" ]]; then
    (cd "$here/../.." && sha256sum --quiet --check --strict SHA256SUMS)
fi
parent=$(dirname -- "$prefix")
mkdir -p -- "$parent"
stage=$(mktemp -d "$parent/.browser-build.XXXXXXXX")
cleanup() {
    if [[ "$stage" == "$parent"/.browser-build.???????? && -d "$stage" && ! -L "$stage" ]]; then
        rm -rf -- "$stage"
    fi
}
trap cleanup EXIT
if [[ -z "$archive" ]]; then
    [[ ${#offline[@]} -eq 0 ]] || { echo 'Supply --archive and a populated npm cache.' >&2; exit 2; }
    archive="$stage/headless.zip"
    curl --fail --location --show-error --proto '=https' --proto-redir '=https' --max-time 900 --retry 2 \
        'https://cdn.playwright.dev/builds/cft/161.0.8219.4/linux64/chrome-headless-shell-linux64.zip' -o "$archive"
fi
expected=5a72bbd73f9031eaca95a604d8e0c2a88286bf35109f2036928ca28c0152a430
[[ $(sha256sum <"$archive") == "$expected  -" ]] || { echo 'Unexpected Chromium archive.' >&2; exit 1; }
mkdir "$stage/runtime"
(
    cd "$stage/runtime"
    cp "$here"/browser/package{,-lock}.json .
    npm ci --ignore-scripts --no-fund --no-audit --registry=https://registry.npmjs.org/ "${offline[@]}"
    unzip -q "$archive"
    browser="$PWD/chrome-headless-shell-linux64/chrome-headless-shell"
    "$browser" --version
    /usr/bin/node -e 'if (require("playwright-core/package.json").version !== "1.66.1") process.exit(1)'
    find . -type f ! -name SHA256SUMS -print0 | LC_ALL=C sort -z | xargs -0 sha256sum >SHA256SUMS
    sha256sum --check --quiet SHA256SUMS
)
mv -T --no-clobber -- "$stage/runtime" "$prefix"
[[ ! -e "$stage/runtime" ]] || exit 1
printf 'Runtime ready at %s\n' "$prefix"
