# Oracle VirtualBox

手册版本 0.2.4。

## 用途与边界

盘点 VirtualBox CLI 版本与运行 VM，辅助后续独立 Provider 验证。

## 支持范围与安装版本

Oracle 对应 Windows / Linux 发行版本；将 Windows host、VM guest 与 Extension Pack 版本分开。

通过受信任厂商路径安装和验证版本。普通 Provider 探测仅需 CLI 与读取权限，额外扩展按所需功能单独审核。

## 前置检查与权限

确认 VBoxManage 在 PATH 或厂商安装路径。核对测试 VM 名称或 UUID 与当前用户注册表。

## 最小可运行示例

    VBoxManage --version
    VBoxManage list runningvms

## 预期结果与排查

版本输出含实际构建号。没有运行 VM 时列表可为空。介质或 VM 状态验证需指定独立样例。

## 性能与安全

记录 VM 查询、冷启动、快照和磁盘 I/O 的独立时延，保留现有网卡及虚拟盘状态。

## 许可证与再分发

VirtualBox 基础包与 Extension Pack 分开按目标包许可审核；发布材料记录具体版号。

## AgentOS 集成

Virtualization 档案展示 CLI 与宿主 Provider 状态。 [Windows 宿主探测](../../offline/studio/environment/host-probe.ps1)

## 证据状态

**not-tested**。Provider 文档与源码已读；没有本轮 VirtualBox 生命周期实测回执。

[上游文档](https://docs.oracle.com/en/virtualization/virtualbox/7.2/user/vboxmanage.html)
