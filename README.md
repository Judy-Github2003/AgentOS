# AgentOS MCP Console · 0.3.7

在 Codex 直接使用 [Windows 桌面 MCP](docs/studio-031.md)。通过 --desktop-agent-mcp 接入后，Codex 可发现窗口、选择目标、按控件操作、等待结果、核验并保存可复用步骤。无需另配模型密钥。原来的手选窗口入口保持独立。

保留[实时助手](lab/live036/README.md)。在「桌面助手」打开文字指令栏，在目标软件中按 Ctrl+Shift+Space 呼出。支持本机窗口操作、按标题切换标签、快捷指令，以及可选的视觉模型与流式操作。通过 --live-check 自检运行包。

在「桌面助手」选择一个 Windows 应用窗口，用蓝框定位控件，编排步骤和填写内容，预览后执行。可暂停、继续、保存和重新定位同一应用的流程。支持专用 stdio MCP `--desktop-mcp` 和单次最多 8 个控件的条件执行。左侧「Windows 自动化」保留 Power Automate 的独立接入。详见 [桌面接口与验证](lab/desktop034/README.md)。

保留 Notion 日本区域技能包的地址兼容性，继续限制下载主机、路径、签名参数和归档大小。沿用当前 Windows 用户的本机连接。

[上一正式版 0.2.9](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.2.9) · [操作说明](docs/studio-031.md) · [独立实验工具](lab/preview029/README.md)

解压整个 Windows 包，双击 `AgentOS-Studio.exe`。在「系统发现」导入脱敏的 OpenAPI 或 Swagger JSON，查看可用操作、参数、认证要求和可能的影响。在「MCP 工具」测试本地连接并复制客户端配置。业务写入核验仅针对自建的隔离 Gitea 和合成数据。通用接口发现工具只读，文档声明不代表真实账号权限。

新增 Windows 自动化页，支持微软商店版 Power Automate Desktop 的本机状态、动作搜索和 Robin 静态校验。使用 --pad-mcp 可独立提供这三种能力。共 23 项可直接调用的本机操作。使用 `AgentOS-Studio.exe --api capabilities` 查看参数和影响。Notion MCP 可选 `--manage` 模式，新增状态、连接验证和增量同步。客户端加入基础配色。本机可预览和导出 21 份仓库技能。连接 Notion 后按需增量同步，通过两个只读 MCP 工具让 AI 搜索并读取你明确开放的版本。未获授权的内容不会进入 MCP 结果。连接令牌仅填在本机 Studio。详见 [接入说明](docs/studio-031.md)。

### 构建与自检

使用 Windows x64、PowerShell 7.4 及以上、Git、Rust 和 Node.js 24。构建脚本会安装前端依赖并运行测试。旧版运行时取自本仓库 0.2.8 发行包并核对固定摘要。请在独立工作树中执行，输出目录必须尚未创建。

```powershell
gh release download agentos-v0.2.8 --repo Judy-Github2003/agentos-p0 --pattern AgentOS-MCP-Console-0.2.8.zip --dir $env:TEMP
./scripts/ci029/Build.ps1 -BaseArchive "$env:TEMP/AgentOS-MCP-Console-0.2.8.zip" -WorkDir "$env:TEMP/studio036-build"
./scripts/ci029/Check-Bundle.ps1 -Version 0.3.6 -PackageDir "$env:TEMP/studio036-build/out" -ExtractTo "$env:TEMP/studio036-check"
```

解压版支持 `--verify-bundle` 离线检查清单、21 份内置技能与 6 个 MCP 服务。单独使用 `--check-updates` 只查询 GitHub 正式版。`--verify-trial` 会在本地创建一次独立的 Gitea 服务和合成记录，首次需要下载经校验的服务程序。各命令以退出码 0 表示检查通过。Windows 客户端未做 Authenticode 签名。

以下保留 P0 初始实验说明。

# AgentOS P0

AgentOS 面向 AI Agent 的 Linux 桌面执行环境。本阶段在 **本机 Fedora 45 WSL2** 内启动受控 GTK 应用，用 AT-SPI 查询和操作控件，独立收集事件，再通过本机 stdio MCP 提供这些能力。Max、Standard 和 Nano 后续共享核心代码、MCP 契约和测试。

## 在本机运行

在 Windows PowerShell 进入已安装的发行版。

```powershell
wsl -d FedoraLinux-45
```

在 Fedora WSL 终端进入本仓库目录，安装项目依赖并运行实际验收。

```bash
bash scripts/install-fedora-p0.sh
python3 scripts/verify-wsl-p0.py
```

Fedora Workstation Live ISO 可另行用于完整的 Workstation 虚拟机。这里使用 Fedora 官方 WSL 发行版，桌面由 Xvfb 提供。[Fedora WSL 镜像和其他安装介质](https://fedoraproject.org/misc/)

验收在两套独立 Xvfb 桌面中启动真实 MCP 客户端，测试控件树、语义操作与事件，再分开测试坐标输入和 PNG 截图，并检查进程回收。输出位于命令打印的 `.local/p0-…` 目录，也可通过 `--output-dir` 指定一个空目录。

## 手动操作一个测试桌面

```bash
bash scripts/desktop-start.sh demo
bash scripts/desktop-status.sh demo
bash scripts/desktop-screenshot.sh demo ./demo.png
bash scripts/desktop-stop.sh demo
```

如需自己的 MCP 客户端，启动脚本会输出实例的 `session.json` 路径。用 `python3 mcp/agentos_server.py --state <该路径>` 作为客户端的 stdio 启动命令。在 WSL 终端内开展测试，运行目录位于 Linux 文件系统。

## 项目资料

| 文档 | 用途 |
| --- | --- |
| [用户原始任务书](docs/AgentOS-P0-任务书.md) | 原始双节点目标、A–H 任务和验收要求 |
| [执行交接](HANDOFF.md) | 当前本机 WSL2 执行入口和原型任务 |
| [执行记录](docs/EXECUTION_RECORD.md) | 双节点调查、部署尝试和路线变化 |
| [环境基线](ENVIRONMENT_BASELINE.md) | 两台机器的已知配置、虚拟化和网络 |
| [架构](ARCHITECTURE.md) | 隔离桌面、观察器和 MCP 运行方式 |
| [MCP 契约](MCP_CONTRACT.md) | 12 项工具、事件字段和验收方法 |
| [P0 验收记录](P0_ACCEPTANCE.md) | 已通过和待补的实际证据 |
| [性能基准](BENCHMARK_BASELINE.md) | 20 次真实 MCP 采样和空闲资源 |
| [下一阶段任务](NEXT_TASKS.md) | 本机原型后续执行顺序 |
