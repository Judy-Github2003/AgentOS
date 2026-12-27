#!/usr/bin/env bash
# Use the existing Fedora desktop launcher with process-scoped accessibility.
set -eu
notice() {
    printf '%s\n' "$1" >&2
    if command -v notify-send >/dev/null; then
        notify-send -i chatgpt 'Codex · AgentOS 无障碍' "$1" || :
    fi
}
app="$HOME/.local/bin/chatgpt"
if [[ ! -x "$app" ]]; then app=/usr/bin/chatgpt; fi
if [[ ! -x "$app" ]]; then
    notice '未找到 ChatGPT 桌面客户端。'
    exit 2
fi
if pgrep -x -u "$(id -u)" ChatGPT >/dev/null; then
    notice 'ChatGPT / Codex 已在运行。请先完成任务，从应用菜单退出，再使用这个入口。'
    exit 3
else
    status=$?
    if [[ "$status" != 1 ]]; then
        notice '无法确认客户端状态，未启动新进程。'
        exit 4
    fi
fi
export ACCESSIBILITY_ENABLED=1
exec "$app" --force-renderer-accessibility=complete
