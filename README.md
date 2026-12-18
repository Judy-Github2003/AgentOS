# AgentOS · 0.2.9-alpha.1

[下载 Windows 实验工具](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.2.9-alpha.1) · [预览版使用与编译说明](lab/preview029/README.md) · [Studio 0.2.8 稳定版](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.2.8)

本分支在 0.2.8 之上收录独立工具，包括 Gitea 接口发现与写入核验、公开库存查询、Windows 只读诊断和合成对象测试。桌面控制台仍为 0.2.8。使用预览版时先解压到独立目录，再在目录内运行 `node smoke.mjs`。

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
