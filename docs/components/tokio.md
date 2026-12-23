# Tokio / 异步任务监督

手册版本 0.2.4。

## 用途与边界

在 Gateway 和 Adapter 中处理并行请求、超时、取消和优雅退出。短小同步检查可用同步实现。

## 支持范围与安装版本

Rust 所支持的 Windows / Linux。当前 Gateway 锁定 Tokio 1.54.1；新 target 重新编译和测试。

从 Cargo.lock 恢复依赖，使用允许的 crate registry。普通用户可运行单元测试。开始业务压测需使用专用实验状态。

## 前置检查与权限

确认 Runtime 线程模型、启用的 Cargo features、队列上限、关闭信号和每项任务的寿命。

## 最小可运行示例

    cargo tree --locked --manifest-path pilot/gateway/Cargo.toml -i tokio
    cargo test --release --locked --manifest-path adapters/mall-023/Cargo.toml

## 预期结果与排查

依赖树显示选定版本。账本测试应保留互斥、冲突和重启后原键回读。HTTP 超时后先看提交点、子进程退出及账本状态。

## 性能与安全

分别记录等待时间、执行时间和重试次数。广播取消后等待任务退出，给同步 I/O 使用独立线程或阻塞池。

## 许可证与再分发

Tokio crate 声明 MIT；锁文件中的传递依赖逐项记录。

## AgentOS 集成

Gateway 的并发控制和 Mall Adapter 的原键重放。 [Mall 验收](../../pilot/checks/mall-verify.md)

## 证据状态

**locally-tested**。本机 Mall Adapter 账本单元测试覆盖跨 Host 保留、互斥和中断。业务并发指标看本轮报告。

[上游文档](https://tokio.rs/tokio/topics/shutdown)
