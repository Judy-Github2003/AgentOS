---
name: ebpf-observer
description: 评估 AgentOS P0 的 eBPF 内核诊断可用性和历史证据。
---

# ebpf-observer

1. 在目标 Linux 仅核对内核、BTF 和既有证据，确认实验样本范围。
2. Linux 只读执行 `uname -r` 和 `test -r /sys/kernel/btf/vmlinux`。
3. BTF 存在只证明有兼容依据。引用 P0 的测试回执，记录真实权限、内核以及未复测部分。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
