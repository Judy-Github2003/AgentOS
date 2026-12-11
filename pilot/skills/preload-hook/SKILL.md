---
name: preload-hook
description: 排查自有 ELF 的动态依赖与 AgentOS P0 链接诊断。
---

# preload-hook

1. 确认程序是动态链接的同架构 ELF，检查 NEEDED 和 RUNPATH。
2. 在 Linux 构建目录运行 `readelf -d ./owned-fixture`。
3. 用程序正常启动的基线日志核验问题，发现不同架构或链接器时按实际错误记录。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
