# AgentOS 0.2.4 组件知识库

22 份手册随发布包分发，可直接用 Markdown 阅读。 [机器可读索引](index.json) 支持按名称、组件 ID、关键词、类别或证据状态检索，也提供额外构建工具的查询映射。需要由 AI 执行具体工作时，打开 [可导出 Skills](../../skills/0.2.4/README.md)。

## 证据怎么读

- **locally-tested** 表示文档列出了本机已经复验的限定路径，并注明 0.2.3 基线或 0.2.4 测试范围。
- **source-reviewed** 表示已审查实现、配置或官方说明，实机结论以对应测试回执为准。
- **not-tested** 表示确切的 Provider、图形会话或工作负载还需要单独验收。

## 构建工具版本与安装位置

Windows x64 的 Rust/Cargo、CMake、Git、Python、Node、pnpm、JDK 17、Maven 和可选 Frida 固定版本、发行方、许可、下载来源及 SHA-256 均从 [安装锁](../../offline/studio/environment/installers.json) 查。计划里出现锁定版本表示当前发行包的预期来源，实机已安装版本和变更取自环境快照及安装后复验。

Windows 工具用对应的版本命令复验，例如 Git 使用 git --version，Python 使用 python --version，Node/npm/pnpm 各自检查。JDK 同时检查 java 和 javac，再从 Maven 的 mvn -v 输出核对实际调用的 Java。多版本并存时，以计划所对应的私有安装路径检查，继而刷新 Studio 环境页。

Linux 的工具和系统包按目标发行版及架构规划。查询 APT/DNF 事务，审批后再次检查包名、候选版本和影响集合，安装完成后检查实际包版本、命令和退出码。

## 手册目录

### 构建与链接

- [Rust / Cargo / rustup](rust.md) · locally-tested
- [Tokio / 异步任务监督](tokio.md) · locally-tested
- [C / C++ / ABI](c-cpp-abi.md) · locally-tested
- [Clang / LLVM / CMake](clang-llvm-cmake.md) · locally-tested

### 分层能力诊断

- [ELF / glibc / readelf / objdump](elf-glibc.md) · source-reviewed
- [eBPF / libbpf / CO-RE](ebpf.md) · source-reviewed
- [Uprobe / Uretprobe](uprobe.md) · source-reviewed
- [LD_PRELOAD / 动态链接装载](ld-preload.md) · source-reviewed
- [Frida / Frida Gum](frida.md) · source-reviewed
- [Cheat Engine / Linux 社区实现 / cescan](cheat-engine-cescan.md) · source-reviewed

### 桌面与会话

- [AT-SPI / D-Bus](at-spi-dbus.md) · not-tested
- [Wayland / PipeWire / libei](wayland-pipewire-libei.md) · not-tested

### 浏览器取证

- [Playwright / Chromium / CDP](playwright-chromium.md) · locally-tested

### 环境与软件包

- [Debian APT](debian-apt.md) · locally-tested
- [Fedora DNF / DNF5](fedora-dnf.md) · source-reviewed
- [WSL2 / 多发行版](wsl2.md) · locally-tested
- [Docker / Compose](docker-compose.md) · locally-tested

### 虚拟化 Provider

- [VMware Workstation](vmware.md) · not-tested
- [Oracle VirtualBox](virtualbox.md) · not-tested
- [Microsoft Hyper-V](hyper-v.md) · not-tested

### MCP 与交付

- [MCP Client / Server / Gateway](mcp-gateway.md) · locally-tested
- [ACP / SBOM / 签名](acp-sbom-signing.md) · locally-tested
