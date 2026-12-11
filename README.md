# AgentOS P0

AgentOS 面向 AI Agent 的 Linux 桌面执行环境。本阶段验证一条最小链路：在独立的虚拟桌面中启动一个 GTK 应用，用 AT-SPI 查询和操作控件，独立收集事件，再通过本机 stdio MCP 提供这些能力。Max、Standard 和 Nano 后续共享核心代码、MCP 契约和测试。

## 给美国节点上的 ChatGPT

先读 [执行交接](HANDOFF.md)，把全文复制到美国云机上的 ChatGPT，再附上本仓库链接。请在云机上使用本机终端或已授权的本机工具验证 Fedora，按交接顺序完成桌面控制。仓库为私有，需要在该节点登录具有仓库读取权限的 GitHub 账户才能读取完整资料。

## 项目资料

| 文档 | 用途 |
| --- | --- |
| [用户原始任务书](docs/AgentOS-P0-任务书.md) | 项目背景、A–H 任务、验收标准和交付物 |
| [执行记录](docs/EXECUTION_RECORD.md) | 双节点检查、部署尝试、实际结果和交接决定 |
| [环境基线](ENVIRONMENT_BASELINE.md) | 本机与美国节点的已观察配置、联网和虚拟化状态 |
| [架构草案](ARCHITECTURE.md) | 隔离桌面、观察器和 MCP 的建议结构 |
| [MCP 契约草案](MCP_CONTRACT.md) | 12 个接口、事件字段、错误和实际客户端验收方法 |
| [P0 验收记录](P0_ACCEPTANCE.md) | 逐项区分已通过、待执行和待验证 |
| [下一阶段任务](NEXT_TASKS.md) | 美国节点接手后可照做的执行顺序 |
| [Windows 节点调查脚本](scripts/inspect-windows-node.ps1) | 只读收集 WSL、虚拟化、服务和官方 HTTPS 连通性 |
| [本机 Fedora 实测摘录](docs/evidence/local-fedora45-wsl2.txt) | Fedora 45、WSL2、systemd 和官方仓库连通性复测证据 |

## 当前已验证

本机已实际启动 Fedora 45 WSL2，确认 systemd 和 Fedora 官方仓库可用。美国节点已通过 RDP 进入 Windows Server 2025，实查 16 个逻辑处理器、16 GB 内存和约 150 GB 磁盘。美国节点的 Fedora 及嵌套虚拟化、桌面控制原型、远程 Codex 和双节点代码同步都等待实机验收。

本仓库保存当前交接资料和脚本。后续桌面控制源码和同一版本对应的测试产物由执行方提交，验收结果以该版本的实测证据为准。
