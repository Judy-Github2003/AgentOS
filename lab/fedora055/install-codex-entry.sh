#!/usr/bin/env bash
# Add an optional launcher for this user only. Never invoke or quit the client.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
data=$(realpath -m -- "${XDG_DATA_HOME:-$HOME/.local/share}")
case "$data" in
    *[!a-zA-Z0-9_./-]*) echo 'An absolute XDG data path without shell metacharacters is required.' >&2; exit 2;;
esac
apps="$data/applications"
bin="$data/agentos/launchers"
mkdir -p -- "$apps" "$bin"
launcher="$bin/codex-accessible.sh"
entry="$apps/agentos-codex-accessible.desktop"
tmp=$(mktemp -d "$bin/.install.XXXXXXXX")
trap 'rm -f -- "$tmp/codex-accessible.sh" "$tmp/entry.desktop"; rmdir -- "$tmp"' EXIT
install -m 700 "$here/codex-accessible.sh" "$tmp/codex-accessible.sh"
bash -n "$tmp/codex-accessible.sh"
cat > "$tmp/entry.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Codex · AgentOS 无障碍
Comment=使用当前用户的 ChatGPT 配置启动，并为本次进程开启 AT-SPI 控件支持
Keywords=AgentOS;Codex;ChatGPT;AT-SPI;无障碍;
Icon=chatgpt
Exec=$launcher
TryExec=$launcher
Terminal=false
StartupNotify=true
Categories=Development;
EOF
desktop-file-validate "$tmp/entry.desktop"
for f in "$launcher" "$entry"; do
    if [[ "$f" == "$entry" ]]; then src="$tmp/entry.desktop"; else src="$tmp/codex-accessible.sh"; fi
    if [[ -L "$f" || ( -e "$f" && ! -f "$f" ) ]] || { [[ -e "$f" ]] && ! cmp -s "$src" "$f"; }; then
        echo "Existing launcher differs, leaving it unchanged: $f" >&2
        exit 3
    fi
done
if [[ ! -e "$launcher" ]]; then ln -- "$tmp/codex-accessible.sh" "$launcher"; fi
if [[ ! -e "$entry" ]]; then ln -- "$tmp/entry.desktop" "$entry"; fi
printf '%s\n' "$entry"
