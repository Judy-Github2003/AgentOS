# 第一阶段 · 本机环境

2026-12-11 14:18（上海时间）采样。静态配置、软件包和活动状态分别列出。仅检查本机，现有桌面验收数据见[仓库基线](P0_REPOSITORY_BASELINE.md)。

| 对象 | 采样结果 |
| --- | --- |
| Windows | Windows 11 Pro 26H2，10.0.26300.9974。i7-14650HX，16 物理核心、24 逻辑处理器，系统可见内存 33,276,456 KiB。C: 剩余约 177.34 GiB。 |
| WSL | WSL 3.0.5.0，WSLg 1.0.79。`wsl --list --verbose` 仅列 FedoraLinux-45，默认、运行中、第 2 代。 |
| Linux | Fedora Linux 45 (WSL)，x86_64，内核 6.18.58.1-microsoft-standard-WSL2，24 个逻辑 CPU。 |
| 资源 | 来宾 MemTotal 16,627,220,480 B，采样时约 14.25 GiB 可用，4 GiB swap 当时未用。根分区 ext4 显示容量 1007G，可用约 954G；动态虚拟盘的实际增长还受 C: 可用空间限制。 |
| init 和仓库 | PID 1 为 systemd，系统级状态 running；D-Bus/broker 活跃。`dnf5 -C repo list --enabled` 用本地缓存列出 fedora、fedora-cisco-openh264、updates。 |
| 图形会话 | DISPLAY=:0、wayland-0，运行目录 /run/user/1000。Wayland、AT-SPI bus、PipeWire 套接字存在；Xvfb 与 Openbox 已安装，采样时均无运行实例。不同桌面实例使用各自的显示和会话总线。 |
| 已装 RPM | at-spi2-core 2.62.2、D-Bus 1.16.2、GTK 3.24.52 / 4.24.2、Xvfb 21.1.26、Openbox 3.6.1、libwayland-client 1.26.0、PipeWire 1.6.12、libei 1.6.0、libbpf 1.7.0。 |
| 开发与浏览器 | Fedora PATH 未找到 rustc/cargo、gcc/clang、zig、Chromium、bpftool、bpftrace、perf。未在标准用户 Cargo 位置找到 rustc/cargo。Windows 当前 PowerShell PATH 亦未找到上述三类编译器。自定义安装目录未作全盘搜索。此为准备前快照。随后在 Fedora 私有目录运行了 rustc 1.100.1、GCC 16.2.1、Playwright 1.66.0 及 Chromium Headless Shell 160.0.8195.19；系统 PATH 不依赖这些私有安装。 |

## 核验入口

Windows 使用 `wsl --version`、`wsl --list --verbose`、系统版本与 CPU/内存信息以及 C: 空间。Fedora 使用 `uname -a`、`cat /etc/os-release`、`cat /proc/version`、`lscpu`、`free -h`、`df -h`、`systemctl is-system-running`、RPM 查询和本地 socket 存在性检查。当前 WSL 启动提示 NAT 模式未镜像 Windows 的 localhost 代理。开发机代理配置和令牌不属于盘点内容。

可复用现有 Linux 图形会话与隔离 GTK 样例。Fedora 里的用户态程序、WSLg 的 Windows 显示端、Windows 原生 ERP 和另一个 Engine 的容器分别保留来源标识。原生 Windows 进程的业务可访问性需要 Windows UI Automation（UIA）适配器。
