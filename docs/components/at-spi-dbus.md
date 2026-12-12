# AT-SPI / D-Bus

手册版本 0.2.4。

## 用途与边界

确认桌面辅助功能树和会话总线。适合测试自有应用的角色、名称和可访问属性。

## 支持范围与安装版本

Linux 图形桌面。程序安装、当前用户会话与 app 暴露的对象分别印证；普通 headless WSL 仅记录实际会话结果。

发行版计划可补齐匹配的 at-spi2-core 或开发包。权限来自用户会话及桌面配置。

## 前置检查与权限

确认测试用户会话、目标应用和工具包。busctl 需连接当前用户总线。

## 最小可运行示例

    pkg-config --modversion atspi-2
    busctl --user --no-pager list

## 预期结果与排查

开发元数据存在时输出版本。当前用户总线可用时显示会话服务。总线错误先确认显示会话和用户身份，再核对应用是否启用辅助功能。

## 性能与安全

采样聚焦目标窗口与关键状态，减少跨进程消息。证据仅保留确需的 UI 属性，敏感字段遮盖。

## 许可证与再分发

保留 AT-SPI、GLib 和总线实现各自的发行包许可证。

## AgentOS 集成

Desktop 档案区分开发元数据、D-Bus 会话和目标应用层。 [Guest Probe](../../offline/studio/environment/guest-probe.sh)

## 证据状态

**not-tested**。知识库核对上游架构；本轮手册没有图形会话 AT-SPI 完整样例回执。

[上游文档](https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/architecture.html)
