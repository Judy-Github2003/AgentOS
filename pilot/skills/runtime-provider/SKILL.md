---
name: runtime-provider
description: 核对 WSL 试点生命周期与选用其他虚拟化平台。
---

# runtime-provider

1. 确认 `AgentOS-Debian-Pilot` 是独立的受管实例，再调用对应运行时操作。
2. PowerShell 执行 `windows/agentos.exe runtime status` 和 `windows/agentos-pilotd.exe providers`。
3. 验证平台状态、权限、后端版本和普通 UID。备份记录与 VM 检测日志需分别保留。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
