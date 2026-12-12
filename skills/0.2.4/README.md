# AgentOS 0.2.4 AI Skills

每个目录含一个带 YAML 元数据的 SKILL.md。Codex、DeepSeek Harness、Claude 或其他支持文件输入的客户端均可直接阅读。需要保持文档链接可用时，一并保留发布包内的仓库目录结构。技能前置说明和命令使用各地实际工具，环境、凭据和执行批准沿用调用者的明确授权。

- [AgentOS 环境诊断](environment-diagnosis/SKILL.md)。使用 Studio 和只读命令检查 Windows、多个 WSL 发行版、环境档案及快照差异。
- [环境组件安装与复验](safe-component-install/SKILL.md)。为 AgentOS Windows、Debian、Fedora 按依赖和用户批准执行固定来源的安装计划。
- [Rust 工具链](rust-toolchain/SKILL.md)。为 AgentOS 的 Windows 或 Linux 构建工作区复核 Rust、Cargo、目标和链接器。
- [eBPF 分层能力诊断](ebpf-capability/SKILL.md)。对 Linux、WSL 和容器内的 eBPF 工具、实际内核、BTF、tracefs 与权限做只读盘点。
- [Uprobe / Uretprobe 自有样例诊断](uprobe-debugging/SKILL.md)。在自有 Linux ELF 样例上检查 Uprobe/Uretprobe 的 Build ID、符号、内核接口和执行权限。
- [自有样例内存研究准备](memory-research/SKILL.md)。区分 Cheat Engine、Linux 社区版和 cescan，核对自有样例的受控只读观测条件。
- [Mall ACP 可靠性专项](mall-reliability/SKILL.md)。在 AgentOS 的独立合成 Mall 环境用 Codex 和 DeepSeek 进行多轮次、并发和故障恢复验收。
- [从冻结证据生成 ACP](acp-generator/SKILL.md)。把经授权的冻结观察转换成 AgentOS ACP 草案、MCP Schema、Rust 骨架与审阅包。
- [组件工程手册编写](component-playbook-author/SKILL.md)。维护 AgentOS 的组件工程手册、机器可读索引、版本证据与对应 AI Skill。

开发者可从仓库根目录使用 rg 检索 skills/0.2.4，也可利用 [组件手册索引](../../docs/components/index.json) 查找对应工具。发布版包含手册和技能的 Markdown 文件，阅读可在本地完成。
