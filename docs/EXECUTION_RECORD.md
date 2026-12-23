# AgentOS-P0 项目执行记录

记录截至 2026-12-11（中国标准时间）。P0 的工作目标是让独立 Linux 测试桌面上的 GTK 应用可被 AI 读取、操作和监听，并用真实的 MCP 客户端复现。双节点环境仍在搭建。本机 Fedora 45 已经实际启动，原有 RDP 已验证能进入美国节点 Windows 桌面。美国 Fedora、远端 Codex 和桌面原型仍待实机交付。

相关记录：[双节点环境基线](archive/linux-desktop/ENVIRONMENT_BASELINE.md) · [P0 验收清单](archive/linux-desktop/P0_ACCEPTANCE.md) · [美国节点执行任务](archive/linux-desktop/HANDOFF.md)。

## 执行经过

### 2026-12-10｜本机调查和 Fedora 部署

- 通过 `Get-CimInstance` 检查本机操作系统、CPU、内存、磁盘及可选功能。Windows 11 Pro x64 构建号为 `26300.9974`，处理器为 i7-14650HX（16 核 24 线程），内存 31.73 GiB。部署前 C 盘约有 175.14 GiB 可用。Hyper-V、WSL 和 Virtual Machine Platform 已启用。Hyper-V 虚拟机清单查询因当前权限不足未取得结果，Windows 可以识别正在运行的虚拟化层。
- `wsl --version` 返回 `3.0.5.0`，`wsl --status` 显示默认版本为 2，初次运行 `wsl -l -v` 时没有注册的发行版。`wsl --list --online` 列出 `FedoraLinux-45`。本机已有 Git `2.55.0.windows.5`、Codex CLI `0.174.0-alpha.17`、Node.js `24.20.0`、npm `11.19.0` 和 Windows OpenSSH 客户端。
- 将已下载的 `Fedora-Workstation-Live-45-1.4.x86_64.iso` 用 `Get-FileHash -Algorithm SHA256` 校验，结果与 Fedora 官方发布值相符。保留这份 Workstation Live ISO 用于可行时的独立桌面虚拟机。WSL 使用官方 Fedora WSL 镜像。 [Fedora Workstation 官方校验](https://fedoraproject.org/workstation/download/) · [Fedora WSL 镜像](https://fedoraproject.org/misc/)
- 执行 `wsl --install -d FedoraLinux-45 --no-launch`，安装退出码为 0。下载前段输出缓慢，曾启动一次从 Fedora 官方源获取 WSL 镜像的备用下载。观察到正式安装继续下载并成功注册发行版后，中止备用下载并清理其临时文件。
- 运行 `wsl -d FedoraLinux-45` 完成官方首次启动向导，由向导创建工作用户 `agentos`（UID 1000，wheel 组）。复测 `wsl -l -v` 为 `Running / 2`。`cat /etc/os-release` 显示 Fedora Linux 45 (WSL)，`uname -mr` 显示 `6.18.58.1-microsoft-standard-WSL2 x86_64`，`ps -p 1 -o comm=` 返回 `systemd`。WSL 内见到 `/dev/kvm`，`kvm_intel` 的 `nested` 参数为 `Y`，嵌套虚拟机仍待实际启动验证。本机这次部署使用现有 Windows 虚拟化组件，未触发重启。
- Windows 侧 Fedora 官方站、Fedora 45 仓库入口、Codex GitHub、ChatGPT 页面返回 HTTP 200。Fedora 原生 `curl` 请求仓库 metalink 和 `repomd.xml` 也均返回 HTTP 200。Windows 对 OpenAI API 的无凭据请求得到了 HTTP 401。Fedora WSL 直接请求同一端点超时（curl 28 / HTTP 000），WSL 提示 NAT 模式下的 Windows localhost 代理未映射。随后显式指定经 WSL NAT 网关可达的本机现有代理，单次请求得到 HTTP 401，验证了该代理路径的 HTTPS 连通性。账号授权和真实模型调用仍须分别验收。

### 2026-12-10 至 12-11｜美国节点调查和交接调整

- 原有 RDP 已实际进入桌面。实查为 Windows Server 2025 Datacenter x64、24H2、构建号 `26100.4061`。运行在 KVM 来宾内，可见 16 个逻辑处理器和 16 GB 内存。Windows 识别 C、D 为 SSD（SCSI），卷容量约为 50 GB 和 100 GB，仅检出 Microsoft 远程和基本显示适配器。云服务商网页远程入口报连接失败，VNC 一直停留在连接中。
- 初次命令行接入调查中，Windows 服务列表显示已安装 `sshd`、状态为停止。从本机实测公网 TCP 22 和 WinRM TCP 5985、5986 拒绝连接，RDP TCP 3389 成功。随后准备了 Windows 只读检查脚本和私网接入初始化脚本，两份通过 PowerShell 语法解析，初始化脚本没有远端执行结果。
- 12 月 11 日复核发现美国节点在 Tailscale 私网在线，私网 TCP 3389 已连接、TCP 22 拒绝连接，未完成 SSH 认证。用户随后取消了从本机启用 SSH 后继续推进的路线，指定把 `HANDOFF.md` 交给美国云机上的 ChatGPT，由它在云机内使用已授权的本机工具执行。交接已写明先确认能否访问本机终端和文件系统。当前记录中仍无远端终端调查输出、Fedora 启动、Codex 安装、用户授权或研发结果的回传证据。
- 远端 Windows 作为 KVM 来宾，WSL2 和独立虚拟机的可行性取决于云商宿主开放的嵌套虚拟化及实测启动。现有结果只有 Windows 来宾层信息。本轮未执行远端系统重装或软件包安装。条件具备时，在独立来宾评估 Fedora 45 Workstation。P0 需要的 Xvfb 测试桌面可在已验证的 Fedora WSL2 环境内单独搭建。 [微软 WSL2 虚拟机要求](https://learn.microsoft.com/en-us/windows/wsl/faq#can-i-run-wsl-2-in-a-virtual-machine)

## 任务 A–H 完成边界

| 任务 | 已完成与缺失证据 |
| --- | --- |
| A 双节点环境调查 | **部分完成。** 本机硬件、虚拟化、工具、镜像校验和联网结果已记录。美国节点已通过 RDP 核对 Windows 与硬件。仍需在该节点本机采集 WSL、Hyper-V、嵌套虚拟化、已装工具和 Fedora/OpenAI 官方端点连通性。 |
| B 安装 Fedora | **本机通过，美国节点待执行。** 本机已启动 Fedora 45 WSL2 并访问官方仓库。美国节点需提供真实 Fedora 启动及架构、版本和仓库证据。 |
| C 美国 Fedora 上安装 Codex | **待执行。** 需验证 `codex --version`、`codex login status`、项目文件读取、测试命令执行及文件生成。若要求无头登录，使用官方设备授权，授权步骤由用户完成。 |
| D 基础开发环境 | **待执行。** 需按 Fedora 45 实际包名安装并记录开发、调试、D-Bus、AT-SPI2、GTK、Xvfb、Openbox 等组件状态，逐项验证、报告适用限制。 |
| E 独立 AI 虚拟桌面 | **待执行。** 需提供启动、停止、状态和截图脚本。实测独立显示、X11 授权和 D-Bus 会话、截图、宿主输入隔离，以及正常和失败退出后的进程回收。 |
| F GTK 与 AT-SPI | **待执行。** 需实测 GTK 窗口、控件树、名称/角色/状态、坐标与反查、文本读写、按钮语义调用、弹窗及新增/删除控件。需实际录得文本、状态、新增和删除事件，并证明监听可在模型不轮询、物理鼠标键盘闲置和语义流程无需截图的条件下运行。 |
| G 最小 MCP 服务 | **待执行。** 需提交官方 SDK 的本机 `stdio` 服务和独立监听器，用真实客户端调用 `HANDOFF.md` 列出的接口并保留返回、超时和清理证据。 |
| H 统一 Git 仓库 | **已有首批交接材料，双节点同步待验证。** 需以两个节点实际读取同一提交并核对提交 ID 作为同步证据。 |

## 验收与回传

目前可勾选 **本机 Fedora 环境可用** 和 **能通过已有授权进入美国节点的 Windows 桌面**。完整部署脚本、运行时源码、独立桌面截图、AT-SPI 事件日志、真实 MCP 调用记录和性能基线仍缺实测交付。项目级 `README.md`、`ARCHITECTURE.md`、`MCP_CONTRACT.md`、`BENCHMARK_BASELINE.md` 和 `NEXT_TASKS.md` 的最终内容应随源码和验收结果核对。在两个节点上分别复核同一仓库提交后，再认定双节点同步通过。

美国节点的后续执行入口是 **该机器上的 ChatGPT**。先在云机内检查终端和文件权限，再按 [交接任务](archive/linux-desktop/HANDOFF.md) 完成可运行的 Fedora 环境、桌面与 MCP 验收。回传内容应包含实际运行命令、退出码、关键输出和仓库内证据路径；若只能使用普通聊天功能，记录缺少的本机能力及需要用户完成的最小接入动作。

## 2026-12-11｜本机 WSL2 桌面控制

用户反馈美国云机缺少嵌套虚拟化能力，指定先在本机 Fedora WSL2 实施。复用 FedoraLinux-45 并在发行版内安装 GTK、AT-SPI2、Xvfb、Openbox 和官方 MCP Python SDK。Fedora 的 DBus 1.0 typelib 由 gobject-introspection 提供，加入安装脚本后，脚本可重复执行。

第一轮观察器启动超时。定位到 GTK 子控件查询在禁用 libatspi 缓存后阻塞，恢复缓存策略并改用有界子节点枚举后，观察器进入就绪。GTK 样例的动态按钮经容器的 add/remove 接口操作后，真实监听器收到原生 children-changed 新增和删除事件。

本机最终复跑成功。两个独立实例完成 52 次真实 MCP 调用，20 次基准采样，正常停止与注入故障回收均验证。远程双节点结果仍待实施。

[本机验收](archive/linux-desktop/P0_ACCEPTANCE.md) · [实测指标](archive/linux-desktop/BENCHMARK_BASELINE.md)
