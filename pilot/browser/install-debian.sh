#!/bin/bash
# Optional Browser Pack for the dedicated Debian 13 pilot. Run as root after staging pinned files.
set -euo pipefail
lock="$(dirname "$(realpath "$0")")/versions.json"
read_pin() {
    python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$lock" "$1"
}
node_version=$(read_pin browser-node)
playwright_version=$(read_pin playwright)
node_sha=$(read_pin linux-x64-node-sha256)
archive=$(realpath "${1:?pinned Node Linux x64 archive}")
modules=$(realpath "${2:?directory containing npm ci output node_modules}")
test "$(id -u)" -eq 0
test -f /etc/agentos-install
test -f "$modules/node_modules/playwright/package.json"
test "$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["version"])' "$modules/node_modules/playwright/package.json")" = "$playwright_version"
printf '%s  %s\n' "$node_sha" "$archive" | sha256sum -c -
export DEBIAN_FRONTEND=noninteractive
root=/opt/agentos-browser
printf 'APT source: https://deb.debian.org/debian trixie main\nChromium %s via Playwright %s CDN\n' "$(read_pin chromium)" "$playwright_version"
printf 'deb https://deb.debian.org/debian trixie main\n' >/etc/apt/sources.list.d/agentos-pilot-browser.list
apt-get -o APT::Update::Error-Mode=any update
apt-get -y install xz-utils fonts-noto-cjk libnss3 libnspr4 libatk1.0-0t64 libatk-bridge2.0-0t64 \
    libatspi2.0-0t64 libx11-6 libxcomposite1 libxdamage1 libxext6 libxfixes3 libxrandr2 libgbm1 \
    libxcb1 libxkbcommon0 libasound2t64 libdrm2 libpango-1.0-0 libcairo2 libdbus-1-3 fontconfig
install -d "$root/npm"
tar -xJf "$archive" -C "$root"
cp -r "$modules/node_modules" "$root/npm/"
export PLAYWRIGHT_BROWSERS_PATH=$root/chromium
node=$root/node-v$node_version-linux-x64/bin/node
"$node" "$root/npm/node_modules/playwright/cli.js" install --only-shell chromium
