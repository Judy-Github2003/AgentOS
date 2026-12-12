# VMware Workstation

手册版本 0.2.4。

## 用途与边界

识别已有 VMware Workstation 和当前账户可见的运行 VM。适合在独立虚拟机中准备研究环境。

## 支持范围与安装版本

Windows 或 Linux 的 Workstation。实际版号与厂商支持矩阵从已安装文件读取。

采用厂商批准的安装路径与许可。用户可显式授权专用测试 VM 生命周期验证；普通盘点保留机器状态。

## 前置检查与权限

读取现有 vmrun 的位置与文件版本。确认虚拟化能力、当前账户和工作区 VM 标识。

## 最小可运行示例

    Get-Command vmrun.exe -ErrorAction Stop
    vmrun.exe -T ws list

## 预期结果与排查

输出可访问的运行 VM 数量与路径。列表为空符合没有运行 VM 的情况。执行错误时检查已安装渠道、路径和权限。

## 性能与安全

清单查询和冷启动分开记录。快照及磁盘占用按具体 VM 计量。生命周期操作只作用于经过授权的独立样例。

## 许可证与再分发

遵守 VMware by Broadcom 的产品许可与再分发条款，许可证版本随安装渠道确认。

## AgentOS 集成

Virtualization 档案读取 Workstation 工具版本。 [Windows 宿主探测](../../offline/studio/environment/host-probe.ps1)

## 证据状态

**not-tested**。已审查探测入口，未取得本轮 VMware 实机启动或停止回执。

[上游文档](https://www.vmware.com/products/desktop-hypervisor/workstation-and-fusion)
