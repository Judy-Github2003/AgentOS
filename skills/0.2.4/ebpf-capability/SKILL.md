---
name: ebpf-capability
description: "对 Linux、WSL 和容器内的 eBPF 工具、实际内核、BTF、tracefs 与权限做只读盘点。"
---

# eBPF 分层能力诊断

## 前置检查

识别进程所用的内核和 UID。由 uname -r 和目标环境清单确定 scope；目标内核版本来自实际输出。

## 执行与复验

1. 用命令查 bpftool、bpftrace、clang、libbpf 工具。分别记录存在和每个版本。
2. 读取可用的内核配置、BTF 文件可读性、tracefs 安装状态及 CapEff。记录权限及 lockdown 的现有值。
3. 把这些结果拆成工具、内核、接口、权限四项，记录未知和受限原因。推进独立自有能力试验要有具体授权和测试目标。 [eBPF 手册](../../../docs/components/ebpf.md)

## 交付证据

内核版本、命令输出、BTF/tracefs、权限状态、缺失层和是否开展自有样例实验。

## 停止条件

访问被拒绝就保留原始信息。维持内核配置、sysctl、挂载和安全状态。
