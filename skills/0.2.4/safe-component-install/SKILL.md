---
name: safe-component-install
description: "为 AgentOS Windows、Debian、Fedora 按依赖和用户批准执行固定来源的安装计划。"
---

# 环境组件安装与复验

## 前置检查

确认目标 scope、版本和当前安装路径。对 Windows 查看安装锁和来源哈希；对 Linux 识别发行版并读取 APT/DNF 精确事务预览。

## 执行与复验

1. 在环境页选择用途和待补齐组件，生成闭包。向用户展示版本、源、许可证、签名或哈希、磁盘占用、权限、重启、会改变的包和回滚范围。
2. 获得对当前计划的批准后应用。目标、版本、源或变更集合漂移时重新计算计划。系统包优先维持当前发行版包管理器的所有权。
3. 在原 scope 重新运行版本/路径命令，核对安装回执里的状态和哈希。失败诊断区分下载、校验、包事务和复验。 [安装锁](../../../offline/studio/environment/installers.json) · [Debian APT](../../../docs/components/debian-apt.md) · [Fedora DNF](../../../docs/components/fedora-dnf.md)

## 交付证据

计划标识、批准后的版本与哈希、事务变更、退出码、复验证据和实际可回滚状态。

## 停止条件

来源或哈希不匹配、请求超出批准事务、涉及重启或宿主安全策略变更时结束本次自动执行，保留预览。
