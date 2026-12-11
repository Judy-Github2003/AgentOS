---
name: rust-engineering
description: 构建并核验 AgentOS 的 Rust 客户端、运行时和适配器。
---

# rust-engineering

1. 先对照基线和 Cargo.lock。Windows 使用独立 Cargo 缓存与 gnullvm 构建 Tauri/Gateway；Debian 二进制用 Linux GNU 构建。
2. PowerShell 或 Linux，在工作树运行 `cargo build --locked --release --manifest-path offline/core/Cargo.toml`。
3. 读取目标机器 `--health` 返回中的版本、SQLite 与 UID，并将实际二进制 SHA-256 记录到回执。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
