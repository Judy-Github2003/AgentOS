---
name: memory-analysis
description: 解释 AgentOS P0 自有内存页实验的范围和证据。
---

# memory-analysis

1. 查找已提交的 CE 和 Frida Gum 自有进程报告，核对 fixture 的所有权与版本。
2. 从源码根目录执行 `rg --files docs/discovery -g '*cheat-engine*' -g '*frida*'`。
3. 引用实测回执并说明 Windows/Linux 环境差异，避免从合成内存页推断业务系统。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
