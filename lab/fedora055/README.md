# AgentOS 在 Fedora 已登录桌面上收发一条消息

适用于本机已经打开的 Codex 原会话。优先检查 AT-SPI。控件树不可用时，使用 GNOME 的一次性桌面共享和输入控制。原有 Xvfb 隔离桌面不受影响。

## 实际范围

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
