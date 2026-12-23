# Fedora DNF / DNF5

手册版本 0.2.4。

## 用途与边界

为选定 Fedora guest 解析精确 NEVRA、试算新增事务并记录来源。包名和模块按 Fedora 实际仓库确定。

## 支持范围与安装版本

Fedora x86_64。实机只把已枚举发行版名称和实际 guest 发行版版本分别记录。DNF4 与 DNF5 参数按对应版本。

由安装管理器固定解析出的 NEVRA，展示审批计划与需要的 guest 权限。目标在依赖路径存在后进入验证。

## 前置检查与权限

记录 /etc/os-release、架构、dnf --version 和已启用仓库。拟写包事务时复核软件源及 RPM 签名。

## 最小可运行示例

    cat /etc/os-release
    dnf --version
    dnf --assumeno install cmake

## 预期结果与排查

dnf 可能以非零退出码表示主动拒绝事务。读取预览的新增、升级、移除和来源；包名不存在时从认可仓库重新选定。

## 性能与安全

缓存、镜像与大包影响耗时，下载与事务分开记录。受保护环境保留已有软件包和 RPM 数据库状态。

## 许可证与再分发

按 RPM 许可与可信发行源记录，许可证详情查看 rpm -qi 与发布包。

## AgentOS 集成

[Linux 安装器](../../offline/studio/src/installer_linux.rs) 用 DNF 预览、显式审批和结果复验。

## 证据状态

**source-reviewed**。Fedora 已被枚举；源码提供 DNF 计划与解析，实际在线成功安装以该 guest 的事务回执为准。

[上游文档](https://dnf5.readthedocs.io/en/latest/commands/install.8.html)
