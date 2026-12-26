#!/usr/bin/bash
# Fixed entry point. Only the manager starts an application session.
set -euo pipefail
umask 077
cd -- "$(dirname -- "$0")"
runtime=$(<runtime/browser-base)
[[ "$runtime" == /* && "$runtime" != *:* && -d "$runtime/node_modules/playwright-core" ]] || exit 2
chrome="$runtime/chrome-headless-shell-linux64/chrome-headless-shell"
[[ -x "$chrome" && -f browser/agentos-browser.cjs && -x /usr/bin/node ]] || exit 2
clean=(/usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 "NODE_PATH=$runtime/node_modules" "AGENTOS_CHROMIUM=$chrome")
if [[ "$#" -eq 1 && "$1" == --check ]]; then
    exec "${clean[@]}" /usr/bin/timeout 4 /usr/bin/node -e '
        if (Number(process.versions.node.split(".")[0]) < 20 ||
            require("playwright-core/package.json").version !== "1.66.1") process.exit(2);
        const origins = require("./browser/agentos-browser.cjs").readOrigins();
        console.log(origins.size);
    '
fi
[[ "$#" -eq 0 && "${AGENTOS_WORKSPACE_ID:-}" =~ ^ws-[0-9a-f]{32}$ ]] || exit 2
exec "${clean[@]}" "AGENTOS_WORKSPACE_ID=$AGENTOS_WORKSPACE_ID" /usr/bin/node browser/agentos-browser.cjs
