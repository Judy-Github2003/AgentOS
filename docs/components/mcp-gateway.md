# MCP Client / Server / Gateway

手册版本 0.2.4。

## 用途与边界

配置 AgentOS 端点并核对 MCP 初始化与工具契约。业务写入依赖授权 ACP 与独立业务回读。

## 支持范围与安装版本

Studio Windows 与已支持 MCP 的客户端。AgentOS 0.2.3 已验证 Codex app-server 和 DeepSeek Harness；本轮二进制版本以部署回执为准。

Rust Gateway 按锁文件编译。各客户端只在其独立试点 Profile 激活配置，业务调用按 Host 授权。

## 前置检查与权限

按 Host 记录传输方式、endpoint 和 tool Schema，确认测试 actor 与业务范围。使用私有路径取凭据。

## 最小可运行示例

    cargo test --release --locked --manifest-path pilot/gateway/Cargo.toml

## 预期结果与排查

单元测试通过后用 Studio 测试连接并读取工具列表。连接失败先区分端口、传输、初始化版本、凭据和工具权限。

## 性能与安全

分别做握手、工具列表和业务调用计时，保存跨 Host 审计和重放。凭据只在目标客户端授权范围使用。

## 许可证与再分发

MCP 规范、依赖库、Gateway 和第三方 Host 各自按其许可和锁清单记录。

## AgentOS 集成

[Mall Harness](../../pilot/checks/mall-harness.md) 记录实际启动和隔离验收； [独立核验](../../pilot/checks/mall-verify.md)。

## 证据状态

**locally-tested**。0.2.3 两 Host 同一 ACP 工具契约和独立 SQL 回执通过；0.2.4 规模和异常结果以本轮报告为准。

[上游文档](https://modelcontextprotocol.io/specification/2025-11-25/server/tools)
