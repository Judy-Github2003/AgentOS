# Rust / Cargo / rustup

手册版本 0.2.4。

## 用途与边界

编译 AgentOS Rust 组件，检查 target、链接器和 Cargo 依赖锁。部署预编译 Runtime 时使用目标环境的运行时检查。

## 支持范围与安装版本

Windows / Linux。0.2.4 Generator 在 Windows x64 gnullvm 工具链实际编译。以工程的 rust-toolchain.toml 或安装计划记录工具链与架构。

在用户目录采用 Windows 计划或官方 rustup 的固定工具链。Debian 和 Fedora 系统软件遵循发行版计划。安装前核对无需全局切换已有默认工具链。

## 前置检查与权限

在选定工作区确认 Cargo.lock、原生链接器和运行目标。收集版本时同时保存 rustc 的 host triplet。

## 最小可运行示例

    rustc -Vv
    cargo --version
    cargo test --release --locked --manifest-path pilot/acp-generator/Cargo.toml

## 预期结果与排查

版本命令有输出，host 与目标相符，测试完成。链接失败时先看 Windows gnullvm 或 MSVC 的库和链接器路径；Cargo 读取锁失败时保留原锁。

## 性能与安全

分开记录冷构建、增量构建与测试运行时间。Cargo 构建会执行依赖的 build.rs，先确认来源和锁清单。

## 许可证与再分发

Rust、Cargo 与 rustup 分别以各自发布包的 MIT / Apache-2.0 许可元数据为准；分发时带对应通知。

## AgentOS 集成

Build 档案检查编译工具，ACP 生成器使用锁文件。 [Generator](../../pilot/acp-generator/README.md)

## 证据状态

**locally-tested**。Windows x64 生成器实际构建及 8 项测试；其他 Rust target 的交叉构建逐目标验收。

[上游文档](https://rust-lang.org/tools/install/) · [补充上游资料](https://doc.rust-lang.org/cargo/commands/cargo-build.html)
