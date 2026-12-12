# Debian APT

手册版本 0.2.4。

## 用途与边界

对选定 Debian 实验 guest 解析包版本和安装闭包，检查增量事务及验证可重现。

## 支持范围与安装版本

Debian amd64。0.2.3 Mall 实验在 Debian 13 trixie 运行；0.2.4 的安装动作以明确目标和事务回执为准。

环境管理器从受信任源解析精确版本并复算同一事务；展示变更与签名信任。系统包写入需要 guest 已获准权限。

## 前置检查与权限

在 guest 记录 /etc/os-release、架构、已安装版本和候选源。先模拟再审批。

## 最小可运行示例

    cat /etc/os-release
    dpkg --print-architecture
    apt-cache policy cmake
    apt-get --simulate --no-remove install cmake

## 预期结果与排查

能看到候选版本和计划新增项。候选为空时检查 Debian release、仓库和元数据时间。升级、移除或未授权源时保留差异返回人工复核。

## 性能与安全

记录获取包元数据、下载和安装耗时，复验固定目标。避免全量系统升级和自动清除。

## 许可证与再分发

APT 事务按仓库信任链验证；记录每个包的 Debian copyright 与上游许可证。

## AgentOS 集成

Linux 安装器使用定向参数、计划和复验。 [Linux 安装器](../../offline/studio/src/installer_linux.rs)

## 证据状态

**locally-tested**。0.2.3 专用 Mall 部署使用 Debian 13；0.2.4 APT 管理器逐事务覆盖由本轮回执单独说明。

[上游文档](https://manpages.debian.org/trixie/apt/apt-get.8.en.html)
