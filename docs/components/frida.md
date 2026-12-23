# Frida / Frida Gum

手册版本 0.2.4。

## 用途与边界

分别确认 Python 绑定、CLI、Gum 构建元数据和自有样例权限。版本检查适用于准备阶段。

## 支持范围与安装版本

Windows x64 或受支持的 Linux 架构。Windows 安装计划固定 Frida Python 绑定 17.5.1；Gum 按独立构建记录。

使用锁定的 Python wheel 和其已核验 SHA-256；Gum 从受信任来源单独固定开发包。保持产品 Core 运行环境独立。

## 前置检查与权限

在计划选定的 Python 或虚拟环境读取包版本。确认测试目标是本工具启动的临时进程。

## 最小可运行示例

    python -c "import frida; print(frida.__version__)"
    pkg-config --modversion frida-gum-1.0

## 预期结果与排查

Python 输出绑定版本，安装了 Gum 开发元数据的 guest 才预期 pkg-config 成功。附加权限需经自有样例复验，包版本不足以判定。

## 性能与安全

版本查询和自有样例有超时。后续性能报告区分注入准备耗时和业务响应时间，禁止扩大到现有服务或用户进程。

## 许可证与再分发

实际 Python wheel 和 Gum 包各自保留随包许可和适用第三方声明，Windows 绑定还核对 [安装锁](../../offline/studio/environment/installers.json)。

## AgentOS 集成

环境与组件显示 Python 包、Gum 元数据、自有样例三类证据。 [Guest Probe](../../offline/studio/environment/guest-probe.sh)

## 证据状态

**source-reviewed**。读取了窗口下载安装源和自有样例入口。Frida 实际附加成功以运行回执为准。

[上游文档](https://frida.re/docs/home/) · [补充上游资料](https://github.com/frida/frida-gum)
