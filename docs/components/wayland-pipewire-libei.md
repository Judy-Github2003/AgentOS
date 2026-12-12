# Wayland / PipeWire / libei

手册版本 0.2.4。

## 用途与边界

确认图形会话、媒体路由与输入模拟门户各自状态。仅在已授权的自有桌面样例内进一步测试。

## 支持范围与安装版本

Linux Wayland 会话。记录 compositor、portal、PipeWire、libei 的实际版本与会话归属。

用发行版计划固定库和 desktop portal 后端，按实际桌面匹配。软件包安装与用户门户授权是两个步骤。

## 前置检查与权限

验证当前 UID、XDG_SESSION_TYPE 和 WAYLAND_DISPLAY。会话已授权时再查 PipeWire 与 portal 路由。

## 最小可运行示例

    printf '%s\n' "$XDG_SESSION_TYPE" "$WAYLAND_DISPLAY"
    pipewire --version
    pkg-config --modversion libei-1.0

## 预期结果与排查

输出会话变量与工具版本。变量有值时继续核对会话、后端和权限。缺库时返回对应可选项状态。

## 性能与安全

图形捕获记录帧率、分辨率和 CPU。授权样例为完成后结束会话，保持正常 portal 提示。

## 许可证与再分发

Wayland、PipeWire、libei 及 portal 后端分别记录许可证和第三方声明。

## AgentOS 集成

Desktop 档案记录会话和软件包。全链路通过需要自有桌面样例与用户授权回执。

## 证据状态

**not-tested**。本轮手册没有门户采集或输入会话实测。

[上游文档](https://wayland.freedesktop.org/docs/html/) · [补充上游资料](https://docs.pipewire.org/) · [附加资料](https://libinput.pages.freedesktop.org/libei/libraries/)
