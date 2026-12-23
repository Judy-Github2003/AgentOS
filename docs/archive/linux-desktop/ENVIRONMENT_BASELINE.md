# AgentOS-P0 双节点环境基线

数据采集于 2026-12-10 至 2026-12-11，使用中国标准时间。美国节点为本次任务接续的轻闪云擎实例，远程地区沿用任务书描述。项目资料位于单独的 Git 仓库。

## 本机节点

| 检查项 | 实测结果 |
| --- | --- |
| Windows | Windows 11 专业版，64 位，构建号 26300.9974 |
| CPU 和内存 | Intel Core i7-14650HX，16 核 24 线程，31.73 GiB |
| 磁盘 | C: 总量 951.20 GiB，部署前检查时可用 175.14 GiB |
| Windows 虚拟化 | Hyper-V、WSL、Virtual Machine Platform 已启用，Windows 报告活动的 hypervisor |
| WSL | WSL 3.0.5.0，默认发行版版本 2。安装前无已注册发行版，官方在线目录列出 `FedoraLinux-45` |
| Fedora | `wsl --install -d FedoraLinux-45 --no-launch` 成功。首次启动后 `wsl -l -v` 显示运行中、版本 2，`/etc/os-release` 为 Fedora Linux 45 (WSL)，`x86_64`，内核 `6.18.58.1-microsoft-standard-WSL2`，PID 1 为 `systemd` |
| Fedora 用户 | 官方首次初始化创建 `agentos`（UID 1000，wheel 组） |
| KVM | WSL 内可见 `/dev/kvm`，`kvm_intel` 的 `nested` 参数为 `Y`。嵌套来宾启动尚未实测 |
| 现有工具 | Git `2.55.0.windows.5`，Codex CLI `0.174.0-alpha.17`，Node `24.20.0`，npm `11.19.0`，Windows OpenSSH 客户端可用。本机 Tailscale 已在线 |
| Fedora 联网 | Windows 访问 Fedora 官方网站和 Fedora 45 仓库 metalink 返回 HTTP 200。Fedora 内用原生 curl 访问仓库 metalink 和发布仓库 `repomd.xml` 均为 HTTP 200 |
| OpenAI 联网 | Windows 访问官方 Codex GitHub、ChatGPT 返回 HTTP 200，OpenAI API 无凭据请求返回 HTTP 401，证实 HTTPS 可达。Fedora 内直接请求 OpenAI API 超时（curl 28 / HTTP 000）。WSL 报告 NAT 模式下未映射 Windows 的 localhost 代理。用 WSL NAT 网关指定本机已有代理做单次探测，OpenAI API 返回 HTTP 401（未认证），确认这一条链路可达。探测通过 curl 参数传入代理 |
| Workstation 媒体 | 已有 `Fedora-Workstation-Live-45-1.4.x86_64.iso`，2,925,092,864 字节，SHA-256 为 `68338c6bfe4f0d64151f2e47efe9f44a8855ad05b460e56b844fb3fa2c9a3beb`，与 Fedora 官方值一致。该 ISO 用于独立桌面 VM。隔离的本机 WSL 安装使用 Fedora 官方 WSL 镜像 |

本机 Fedora 启动复核命令为 `wsl -d FedoraLinux-45 -- uname -mr`、`wsl -d FedoraLinux-45 -- cat /etc/os-release` 和 `wsl -l -v`。本机安装使用已有 Windows 虚拟化组件，无需重启。

官方介质和校验值见 [Fedora Workstation](https://fedoraproject.org/workstation/download/) 、 [Fedora WSL 下载](https://fedoraproject.org/misc/) 和 [微软 WSL 发行版目录](https://github.com/microsoft/WSL/blob/master/distributions/DistributionInfo.json)。

## 美国节点

| 检查项 | 实测结果 |
| --- | --- |
| Windows | 已进入 RDP 桌面。Windows Server 2025 Datacenter，24H2，构建号 `26100.4061`，x64 |
| CPU 和内存 | KVM 来宾，Intel Xeon Platinum 8269CY @ 2.50 GHz，来宾可见 16 个逻辑处理器，16.0 GB RAM |
| 磁盘 | Windows 识别 C: 和 D: 为 SSD（SCSI）。C: 总量 49.9 GB、约 35 GB 可用，D: 总量及可用量均显示为 99.9 GB |
| 显卡 | 当前仅看到 Microsoft Remote Display Adapter 和 Microsoft 基本显示适配器 |
| 现用远程连接 | Windows RDP 在公网 3389 可连接，已进入桌面。之前测试的服务商网页远程报连接失败，VNC 停在连接中 |
| 命令行入口 | Task Manager 的服务列表显示已安装 `OpenSSH SSH Server (sshd)`，状态为停止。从本机探测公网 TCP 22、5985 和 5986 收到拒绝，3389 成功 |
| 历史私网检查 | 2026-12-11 确认美国节点已加入 Tailscale，私网 TCP 3389 可连接，TCP 22 拒绝。随后用户将执行方式调整为由美国节点上的 ChatGPT 或本机工具直接处理 |
| 嵌套虚拟化 | 未取得该实例的供应商确认或 WSL2 来宾实测。KVM 来宾身份和宿主 CPU 型号不足以证明嵌套虚拟化可用 |
| WSL、Hyper-V、Fedora、Codex、Git | 待在美国节点的本机终端采集。美国节点的 Fedora 和 Codex 安装均待实测 |
| 官方网络 | 待在美国节点对 Fedora 仓库、GitHub Codex 发布页、ChatGPT 和 OpenAI API 执行无凭据 HTTPS 测试 |

`scripts/inspect-windows-node.ps1` 可在远端执行只读调查。它采集 Windows 可选功能、CPU 虚拟化字段、WSL 发行版和官方服务连通性。WSL2 还需要云端宿主提供嵌套虚拟化，并以 Fedora 真实启动作为验收。 [微软 Windows Server WSL 文档](https://learn.microsoft.com/zh-cn/windows/wsl/install-on-server) · [微软 WSL2 虚拟机要求](https://learn.microsoft.com/en-us/windows/wsl/faq#can-i-run-wsl-2-in-a-virtual-machine)

## Fedora 桌面版路径

本机保留已验证的 Fedora 45 Workstation Live ISO。美国节点如果经实测可运行嵌套虚拟机，并且存储和网络条件满足，则评估为完整 Workstation 桌面单独创建来宾。纯命令行安装完整 Workstation 可用 Fedora Everything 45 网络安装镜像配合 Kickstart 安装 Workstation 软件组。Workstation Live ISO 更适合允许交互式安装的场景。Fedora WSL2 可以承载独立 Xvfb、Openbox 和 GTK 测试桌面，完整 GNOME 桌面需独立验收。

[Fedora 下载目录](https://fedoraproject.org/misc/) · [Anaconda Live 安装器](https://github.com/rhinstaller/anaconda/blob/main/data/liveinst/liveinst) · [Lorax mkksiso](https://weldr.io/lorax/mkksiso.html)

## 2026-12-11 本机 WSL2 实现阶段

用户反馈美国云机不支持嵌套虚拟化，指定先在本机 Fedora WSL2 研发桌面控制原型。该节点的 Fedora 部署和双节点实测仍待满足环境条件。

本机重新启动已注册的 FedoraLinux-45，确认系统为 Fedora Linux 45 (WSL)，内核为 6.18.58.1-microsoft-standard-WSL2，架构为 x86_64，PID 1 为 systemd。项目依赖由 Fedora DNF 安装到该发行版。再次运行安装脚本已验证依赖齐备，主要版本如下。

| 组件 | 版本 |
| --- | --- |
| Python 和 GTK | Python 3.15.0，GTK 3.24.52 |
| AT-SPI 和 Python 绑定 | at-spi2-core 2.62.2，python3-pyatspi 2.58.2 |
| MCP 官方 Python SDK | Fedora 包 python3-mcp 1.27.1 |
| 显示和窗口管理 | Xvfb 21.1.26，Openbox 3.6.1 |
| 事件库依赖 | gobject-introspection 1.86.0 提供 DBus 1.0 typelib |

安装入口见 [install-fedora-p0.sh](../../../scripts/install-fedora-p0.sh)。
