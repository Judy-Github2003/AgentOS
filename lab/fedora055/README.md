# Fedora 上的 Codex 无障碍启动入口

需要读取控件时，先用这个入口启动客户端。它只给这次启动的进程设置无障碍参数，不会申请屏幕共享、开启读屏、发送消息或修改默认启动器。此目录是独立的 Linux 实验，Windows 客户端的版本仍为 0.5.4。

## 安装与使用

在已经安装 ChatGPT / Codex 桌面客户端的 Fedora GNOME 上，使用当前桌面用户执行。需要 Bash、`desktop-file-validate` 和 `pgrep`。脚本会优先沿用 `~/.local/bin/chatgpt`，找不到时使用 `/usr/bin/chatgpt`。

**只安装入口**　下载[两个启动脚本](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-Fedora-Codex-Launcher.tar.gz)和[校验文件](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-Fedora-Codex-Launcher.tar.gz.sha256)，在下载目录运行以下命令。

```bash
sha256sum -c AgentOS-Fedora-Codex-Launcher.tar.gz.sha256 &&
mkdir -p agentos-launcher &&
tar -xzf AgentOS-Fedora-Codex-Launcher.tar.gz -C agentos-launcher &&
bash agentos-launcher/install-codex-entry.sh
```

**已有源码**　也可直接运行下方命令。两种安装方法任选一种。

```bash
# 在 AgentOS 仓库根目录运行
bash lab/fedora055/install-codex-entry.sh
```

1. 在应用列表搜索 **AgentOS**，确认能看到 **Codex · AgentOS 无障碍**。安装时可以保持原客户端运行。
2. 等现有任务结束，保存草稿并从应用菜单正常退出客户端。若进程仍在运行，新入口会停止，避免另开实例。
3. 从新入口启动。只有这个入口会同时设置 `ACCESSIBILITY_ENABLED=1` 和 `--force-renderer-accessibility=complete`。以后从原图标启动即可恢复原有方式。

安装脚本会在当前用户的数据目录下创建 `applications/agentos-codex-accessible.desktop` 和 `agentos/launchers/codex-accessible.sh`。默认数据目录是 `~/.local/share`。重复安装时若内容不同会停止。要移除入口，仅删除这两个文件即可。

## 验证到了哪一步

| 对象 | 实测结果 |
| --- | --- |
| Fedora 应用菜单 | 用 AgentOS 和 Codex 两个关键词都能找到新入口。默认链接处理程序保持不变。 |
| 隔离 Wayland 桌面中的 Codex 登录页 | 用空白配置启动，AT-SPI 读到 31 个节点和 8 个按钮，能列出按钮的 `press` 动作。未登录或发送消息。 |
| 独立 GTK 测试窗口 | 按控件接口写入文本、调用按钮并读回结果。没有使用截图或坐标点击。 |
| 已登录的 Codex 原会话 | 未完成输入框、发送按钮和回复的端到端验证。不能根据登录页的结果推断聊天区可写。 |

## GNOME 临时共享实验

下面的 `agentos_live.py` 依赖共享画面和模拟输入，与上面的无障碍启动入口相互独立。安装入口不会运行它。若要求全程不读图、不按坐标操作，到此即可。

本实验的 15 项合成测试通过。实机首次联调发现画面滞后和用户同时输入的风险，未提交测试消息。修订版增加了新帧检查和分段输入，复验时共享请求超时。没有已验证的实际收发记录。

- 服务端通过标准输入输出提供八个 MCP 工具。交互客户端也通过 MCP 调用服务端。
- 由操作者在共享画面里核对项目、标题、空白输入框、草稿和最终回复。程序不会自行识别标题。任何能调用该进程的客户端都必须可信。
- `readback` 在本机只读检查指定会话的记录文件。首条元数据、工作目录和文件名必须匹配。它只返回状态、编号对应的用户消息数和匹配的最终答复，最多 700 字。没有读到匹配回复时以客户端复核为准，不补发。
- 工具会按需返回画面。选屏幕时，屏幕上可见的其他内容也可能进入画面。优先选一个窗口。授权期间不要切换窗口。此方式需要人核对，不适合无人值守。
- 使用 [XDG RemoteDesktop](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html) 和 PipeWire，不保存授权令牌、图像文件或剪贴板。共享会在关闭会话或进程退出时终止。

## 在 Fedora 使用

需要 GNOME Wayland、xdg-desktop-portal、Python 3、dbus-python、PyGObject、GStreamer 的 PipeWire 和 appsink 插件、Pillow、MCP Python SDK。测试环境的 MCP SDK 为 1.27.1。请在被授权的桌面用户环境中运行。

```sh
# 在仓库根目录执行
export PYTHONPATH="$PWD/adapters"
cd lab/fedora055
python3 -B -m unittest test_live test_receipt
```

请先在目标客户端打开要操作的会话。准备一个新的 8 至 32 位小写字母数字编号。消息以编号加空格开头，后接简短英文，只允许小写字母、数字、空格、句点。要求回复带回编号。仅在本机可信终端传入非敏感文本。启动参数会出现在本机进程参数中。

```sh
umask 077
driver="$PWD/agentos_live.py"
run_dir=$(mktemp -d "$XDG_RUNTIME_DIR/agentos-live.XXXXXXXX")
cd "$run_dir"
python3 -B "$driver" --client --thread "$thread" --log "$rollout" \
  --cwd "$project" --title "$title" --marker "$marker" --message "$message"
```

`thread` 为原会话 ID，`rollout` 为该会话的完整本地记录路径，`project` 与会话记录的工作目录完全一致，`title` 为窗口中的原会话标题。去掉置于首位的 `--client` 可作为标准 MCP 服务使用。指定 `--client` 时每行输入一个 JSON 数组，第一项是工具名，第二项是参数对象。画面是分行的 JPEG Base64，只在受信任的操作端解码查看。不要将输出保存到公共日志。

| 工具 | 操作与检查 |
|---|---|
| `readback` | 空参数。仅 READY 可以输入。BUSY 等待当前工作完成。 |
| `connect` | 空参数。用户在 GNOME 确认一次。 |
| `observe` | 空参数。返回一次性 ref 和一帧图像。 |
| `point` | 传入 ref、图中逻辑点 x 和 y，在核对标题后聚焦空白编辑框。 |
| `prefix` | 再观察，确认美式英文输入法、标题、焦点和无草稿。传入新 ref、title、empty=true。先只输入编号。默认 evdev，每种键盘模式最多一次。 |
| `compose` | 再观察，传入新 ref、title 和 observed。仅在输入框只有本次编号时补全文字，不回车。 |
| `submit` | 再核对一遍同一标题和实际草稿。传入新 ref、title、逐字读到的 observed。回车前落盘一次性标记。 |
| `disconnect` | 发送后用 readback 和 observe 分别核对原会话新增消息及回复。最后关闭共享。交互客户端可输入 quit 退出。 |

每帧只允许一次操作，65 秒失效。几何变化检查只能发现部分界面变动，不能证明焦点。输入法必须能直接输入 ASCII。若草稿不符、键盘事件中断或结果未知，请先人工核对。不得自动重发。已提交标记只在原运行目录内有效，重复运行前还要核对原会话记录。
