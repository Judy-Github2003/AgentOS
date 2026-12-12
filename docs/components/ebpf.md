# eBPF / libbpf / CO-RE

手册版本 0.2.4。

## 用途与边界

排查用户态工具、实际运行内核、BTF/tracefs 接口和当前权限。优先记录证据，按权限确认能力。

## 支持范围与安装版本

Linux 实际启动内核，含 Windows 上的 WSL2 内核。发行版包版本不能代替内核版本。CO-RE 还需适用目标的 BTF。

仅按选定发行版计划固定 bpftool、bpftrace、clang、libbpf。BTF 和 tracefs 属于内核能力，按实际接口记录。

## 前置检查与权限

确认虚拟机、WSL 或容器对应的实际内核，记录 uname、内核配置可读性、UID 和有效权限。该检查不装载程序。

## 最小可运行示例

    uname -r
    command -v bpftool bpftrace
    pkg-config --modversion libbpf
    if test -r /sys/kernel/btf/vmlinux; then printf '%s\n' 'BTF readable'; fi
    grep -w tracefs /proc/mounts
    awk '/^CapEff:/{print}' /proc/self/status

## 预期结果与排查

分别得到工具、接口和权限状态。找不到文件时区分未导出、未挂载和受限。权限不足时记录原因和阻挡层。

## 性能与安全

只读探测保留超时。受控后续性能实验记录采样频率、事件丢弃、CPU 与样本量。维持 sysctl 和 lockdown 原值。

## 许可证与再分发

Linux 内核、libbpf 和 bpftrace 各自核对 SPDX 或包清单；分发时保存实际使用的组件版本与例外条款。

## AgentOS 集成

Discovery 档案各组件独立显示；[eBPF Skill](../../skills/0.2.4/ebpf-capability/SKILL.md) 使用同一证据层次。

## 证据状态

**source-reviewed**。Guest Probe 当前提供接口与权限检查。程序装载、CO-RE 兼容和事件采集能力需要专项复验。

[上游文档](https://docs.kernel.org/bpf/) · [补充上游资料](https://docs.kernel.org/bpf/btf.html)
