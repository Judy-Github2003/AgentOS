---
name: environment-diagnosis
description: "使用 Studio 和只读命令检查 Windows、多个 WSL 发行版、环境档案及快照差异。"
---

# AgentOS 环境诊断

## 前置检查

确认工作区和允许读取的主机权限。先执行 wsl.exe --list --verbose 和 wsl.exe --list --running --quiet，保存用户发行版与 Docker 管理发行版区分。

## 执行与复验

1. 在 Studio 打开「环境与组件」，先执行常规扫描，再依用途切换档案。需要覆盖停止中的发行版时使用显式扫描选项，预先保留清单与原始运行状态。
2. 逐目标记录 /etc/os-release、架构、实际内核和 scope。将工具缺失、版本不符、内核能力、权限和不适用分别记录。Docker 管理发行版只登记。
3. 导出两次快照，用差异找新增、版本变化和状态变化。扫描失败保留原始提示，复测相关目标。 [WSL2 手册](../../../docs/components/wsl2.md)

## 交付证据

Windows 与各 WSL 版本、scope、档案、状态条目和快照 ID，附缺项与验证方法。

## 停止条件

目标所有权不清、需要改变宿主安全方案或显式启动超出授权的发行版时，保留现状并记录阻塞。
