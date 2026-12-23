---
name: uprobe-debugging
description: "在自有 Linux ELF 样例上检查 Uprobe/Uretprobe 的 Build ID、符号、内核接口和执行权限。"
---

# Uprobe / Uretprobe 自有样例诊断

## 前置检查

选自有的、已知输入输出的 ELF 样例，保存固定构建和 SHA-256。核对当前用户和工作区。

## 执行与复验

1. 对样例运行 readelf -n -Ws 与 objdump -f，记录 Build ID、机器架构、文件类型和候选符号。
2. 检查 tracefs 和 uprobe_events 的可读性。区分接口、权限、优化内联和符号表状态。
3. 如有已批准的专用夹具与采样回执，比较预期调用数、入口/返回事件和退出状态。证据缺失时保留未验证标记。 [Uprobe 手册](../../../docs/components/uprobe.md)

## 交付证据

样例哈希、编译链、目标符号和受限层；若启用专用夹具，记录范围、调用数和清理结果。

## 停止条件

未获授权的样例、权限提升请求、符号及目标归属不确定时结束探测。
