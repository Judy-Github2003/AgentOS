---
name: mcp-integration
description: 接入和验收 AgentOS 本机 MCP Gateway 及客户端。
---

# mcp-integration

1. 选择 Studio 中的 stdio 或 HTTP。HTTP 用独立 Host 凭据，先通过 initialize 和 tools/list。
2. PowerShell 从交付目录运行 `windows/agentos-pilotd.exe gateway-start`。
3. 用 Studio Tool Playground 调用 `runtime.health`，对照 Gateway 审计中的 Host。采购调用须有该 Host 的受控写权限。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
