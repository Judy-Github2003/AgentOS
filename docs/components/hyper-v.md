# Microsoft Hyper-V

手册版本 0.2.4。

## 用途与边界

确认 Hyper-V 管理命令、当前授权和虚拟机状态。排查 WSL 可运行与完整 Hyper-V 管理组件之间的差异。

## 支持范围与安装版本

支持的 Windows Pro、Enterprise 或 Windows Server 版本。固件虚拟化、hypervisor、VMP、Hyper-V cmdlets 各自判断。

厂商路径启用功能、提权或需要重启的步骤要用户确认。清单检查保持服务和虚拟机状态。

## 前置检查与权限

读取操作系统版本与命令可用性，核对当前身份的 Hyper-V 管理权限。

## 最小可运行示例

    Get-Command Get-VM -ErrorAction Stop
    Get-VM | Select-Object Name,State,Generation

## 预期结果与排查

在当前用户获授权且已启用管理模块时显示可访问 VM。找不到命令、拒绝访问、无 VM 分别记录。

## 性能与安全

查询与已授权生命周期测试分开计时。硬件、Windows 功能和安全策略状态保持现有设置。

## 许可证与再分发

按实际 Windows 安装版本的 Microsoft 产品条款记录，避免将 Windows 功能定义成单独可再分发的工具包。

## AgentOS 集成

Virtualization 档案显示固件、VMP、WSL 和 Hyper-V 的独立读回。 [Windows 功能探测](../../offline/studio/environment/host-features.ps1)

## 证据状态

**not-tested**。PowerShell 管理命令依据官方文档，尚无本轮专用 Hyper-V VM 生命周期证据。

[上游文档](https://learn.microsoft.com/en-us/powershell/module/hyper-v/get-vm)
