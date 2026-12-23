# AgentOS P0 后续任务

当前主运行环境是本机 Fedora 45 WSL2。已经完成隔离 Xvfb、GTK、AT-SPI 和真实 MCP 客户端的单机最小闭环。原始双节点范围见 [用户任务书](../../AgentOS-P0-任务书.md)，本机实测见 [验收记录](P0_ACCEPTANCE.md)。

1. 在现有 WSL2 上复测不同的启动与终止路径，持续记录错误、事件丢失和操作延迟。
2. 在新的独立 Linux 测试实例上验证第二类应用的控件树、可访问名称、动作和事件差异。新增适配时继续沿用现有 MCP 接口。
3. 根据可用 Linux 节点条件，再验证跨机器代码复现、美国节点 Fedora 和 Codex 运行。当前 Workstation Live ISO 可供后续独立桌面 VM 使用。
4. 建设 Max、Standard、Nano 规格之前，继续共用同一运行时契约和实际测试证据。
