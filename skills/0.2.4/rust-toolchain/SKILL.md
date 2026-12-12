---
name: rust-toolchain
description: "为 AgentOS 的 Windows 或 Linux 构建工作区复核 Rust、Cargo、目标和链接器。"
---

# Rust 工具链

## 前置检查

读取工作区 rust-toolchain.toml 或目标安装锁、Cargo.lock 和目标平台。普通 Runtime 使用已构建版本时检查执行兼容性。

## 执行与复验

1. 执行 rustc -Vv、cargo --version，核对目标 triplet 和所需链接器。
2. 不足时在选定的构建档案批准固定工具链。保留已有项目默认渠道和链接器选择。
3. 在工作区用 cargo test --locked 与 cargo build --release --locked，检查 native 依赖和目标输出。 [Rust 手册](../../../docs/components/rust.md)

## 交付证据

工具链版本、host/target、链接器、构建及测试退出码和产物 SHA-256。

## 停止条件

目标无法匹配、构建依赖来源不清或安装会覆盖现有工具链时，先定位具体的版本锁、权限或 ABI 缺口。
