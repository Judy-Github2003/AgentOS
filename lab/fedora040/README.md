# Fedora 远程桌面 MCP

Windows 客户端通过 OpenSSH 的标准输入输出调用此程序。每次连接只启动一个指定的 Linux 应用。可以同时连接多次，每次都有自己的 Xvfb、D-Bus、无障碍注册服务、临时 HOME 和会话号。现有的 GNOME 桌面不参与。

## 从源码或精简包安装

使用 Fedora 普通账户，准备新目录。节点部署脚本 `install-local.sh` 不会使用 sudo、改动系统软件包、配置 SSH、注册服务或打开监听端口。编译和测试 Rust 组件时，Cargo 默认从网络获取锁定的依赖。仅当本机已缓存所有依赖时才加 `--offline`。

### 安装前提

- Bash、GNU coreutils、可编译 Rust 2024 edition 和 Cargo.lock v4 的工具链、C 链接器和 glibc 开发文件。已在 Fedora 45 的 Rust 1.98.1、GCC 16 环境中编译过此 Rust 组件。
- Python 3、Python MCP SDK 1.x、jsonschema、PyGObject、pyatspi、GLibUnix、AT-SPI2、D-Bus 以及 gdbus。Fedora 的相关包包括 `python3-mcp python3-jsonschema python3-gobject python3-pyatspi at-spi2-core dbus-daemon glib2`。
- 私有显示环境使用 `xorg-x11-server-Xvfb xorg-x11-xauth xdotool openbox`。两款真实应用需要 `gnome-calculator gnome-text-editor`。本版本按 Fedora 的 /usr/bin 和 /usr/libexec 目录检查应用和无障碍服务。
- 可以完全使用系统安装的依赖，此时桌面进程调用 `/usr/bin/python3`。也可加 `--base` 指向可信的已有运行目录，复用其中的 `env.sh` 和依赖。该脚本将在当前用户权限下执行。旧目录只提供依赖，四个上游 Python 模块都从正在安装的源码中生成。复用方式须保留旧依赖目录。

### Fedora 45 系统依赖准备

如果选择复用已有依赖环境，可跳过本节。全新 Fedora 45 主机可用下面的独立脚本准备原生依赖。在完整仓库或精简包根目录以普通用户运行。默认模式为只读检查，脚本不会自行申请管理员权限。

```sh
bash lab/fedora040/prepare-system.sh --check
bash lab/fedora040/prepare-system.sh --plan
# 仅在确认可以安装系统包后使用
bash lab/fedora040/prepare-system.sh --install
bash lab/fedora040/prepare-system.sh --check
```

- 检查和计划使用系统目录中的工具、RPM 数据库和隔离模式的系统 Python。不会把旧版用户目录里的工具误判为系统已安装。计划列出缺失的直接依赖，实际安装时 DNF 还会解析必需的关联包。已有 RPM 但功能检查失败时，脚本停止并提示排查。
- 只有 `--install` 且确实存在缺项时才会通过 sudo 执行一次 DNF 安装。只启用官方 `fedora` 基础仓库，强制校验 RPM 签名，关闭弱依赖。基础仓库不可用时请先检查该仓库及网络，不会自动切换到 updates、第三方仓库或重试。未执行系统整体升级，不调整安全策略、系统时钟或服务开关。
- 系统存在更新标记、有效离线事务或无法确认的离线状态时，会阻止自动安装。DNF 明确报告已失效的旧事务只提示，不清理、不重新安排、不触发重启。系统包操作后自动重新检查。已具备全部能力时再次运行不会重复安装。
- 返回码 0 表示检查通过、计划成功生成或安装复验通过，1 表示安装事务失败，2 表示调用方式或系统不匹配，3 表示有缺项，4 表示已装组件未通过验证，5 表示系统离线事务状态阻止安装。节点源码部署仍使用普通用户的 `install-local.sh`。


### 打包与安装

已有完整源码仓库时可直接执行安装步骤。若要给另一台机器发送最小源码包，在 Windows 完整仓库根目录使用 PowerShell 7.4 或以上版本执行以下命令。输出路径必须是新文件。

```powershell
./lab/fedora040/package.ps1 -OutputPath ./AgentOS-Fedora-0.4.0-src.tgz
```

脚本按文件白名单打包，输出 SHA-256。归档内仅含 Linux 端所需源码、锁文件、测试、说明和文件摘要，不包含用户目录、SSH 配置、安装环境或测试记录。收到文件后先核对公布的摘要，再解压到新目录。

```sh
sha256sum AgentOS-Fedora-0.4.0-src.tgz
mkdir -m 700 agentos-node-src
tar -xzf AgentOS-Fedora-0.4.0-src.tgz -C agentos-node-src
cd agentos-node-src
sha256sum -c SHA256SUMS
```

在完整仓库根目录或解压目录中任选一种安装方式。目标目录必须尚不存在，避免覆盖已有节点。

```sh
NODE="$HOME/.local/share/agentos/node-040"
# 使用已具备所列依赖的 Fedora 系统
bash lab/fedora040/install-local.sh --prefix "$NODE"
# 或复用现有依赖目录，BASE 需要换为实际位置
bash lab/fedora040/install-local.sh --prefix "$NODE" --base "$BASE"
```

安装成功后可执行 `(cd "$NODE" && sha256sum -c SHA256SUMS)` 检查生成文件。不要移动已安装目录。更新时安装到新目录，并在客户端切换设备根路径。该安装步骤会运行 Rust 单元测试和标准输入输出集成测试，实际桌面访问需单独验证。

- `$NODE/bin/agentos-openapi-mcp` 接收经过脱敏的 OpenAPI JSON 文本，提供只读工具 `discover_openapi` 和 `describe_operation`。
- `$NODE/desktop-mcp.sh calculator` 和 `$NODE/desktop-mcp.sh editor` 分别启动一个私有桌面会话。
- 以上命令使用 MCP 标准输入输出。直接在终端启动会等待请求，关闭输入后停止。


## 使用

在远程 MCP 客户端中，从下面的两条 SSH 命令选择一条。替换设备名、普通用户名和远端安装目录。启动前核实主机指纹。无人值守连接需另行配置该设备的 SSH 认证，脚本不写入或保存口令。

```sh
ssh -T -o StrictHostKeyChecking=yes user@host /path/to/fedora040/desktop-mcp.sh calculator
ssh -T -o StrictHostKeyChecking=yes user@host /path/to/fedora040/desktop-mcp.sh editor
```

初始化 MCP 后先读取 `tools/list`。将工具输入架构的 `properties.instance_id.const` 用于本连接所有请求。不要复用其他连接的控件 ID。

| 操作 | 工具 |
| --- | --- |
| 查询当前运行环境 | `system.info` |
| 列出本会话新开的应用窗口 | `window.list` |
| 读取控件树 | `element.tree`，复杂窗口可传 `max_depth=32`、`max_nodes=1024` |
| 查询控件文本和动作 | `element.inspect` |
| 执行一次已声明的动作 | `element.invoke` |
| 替换文本并回读 | 仅编辑器提供 `element.set_value`。先选择有 `EditableText` 能力和 `multi-line` 状态的空白文档区 |

写入后独立读取结果。出现超时或控件消失时，先重新获取控件树和内容。无法确认结果则记为 UNKNOWN，禁止自动重放写入。远程桌面接口没有截图、OCR、坐标点击或键盘模拟入口。

## 验证与退出

- 在完整的仓库中运行 `python3 -B lab/fedora040/test_profiles.py`，检查进程身份、实例绑定、工具范围和源码兼容性。此组测试不连接桌面。
- 部署后在远端安装目录运行 `timeout --kill-after=12 65 python3 -Bu check_editor.py`，新开一个 GNOME Text Editor，用合成文本验证一次语义写入、独立回读与会话退出。`logs/check-*.json` 含本次合成测试的请求和响应。
- 关闭标准输入结束会话。程序核查应用 PID、启动时刻、可执行文件和进程组，停止专属进程组后再删除临时目录。用 `logs/lan-sessions.jsonl` 中相同的实例号核对退出及清理结果。强制结束进程或突然断电可能留下临时文件，不能将没有回执当作清理成功。

独立会话隔离显示、应用配置与控件归属。应用仍使用登录账户的文件和网络权限。只在可信内网和受控账户下处理已授权的数据，本模块未提供文件系统沙箱。
