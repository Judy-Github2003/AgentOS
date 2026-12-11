# 组件工作手册

Studio 组件库提供同一批组件的检索入口。仓库 `pilot/skills/` 中的 12 份 Skill 可按目录复制到接收方的 Agent Skills 目录。下表的命令适用于已授权的本机环境。版本以源码锁、交付清单和实测回执为准。

| 组件与用途 | 环境和最小验证 | 失败定位、权限和证据 |
|---|---|---|
| Rust / Cargo | Windows 或 Linux 构建机，`cargo metadata --locked --no-deps`。 | 核对目标架构、链接器和锁文件。0.2 Windows 使用 GNU/gnullvm，Rust 1.100.1。MIT / Apache-2.0。 [Rust](https://www.rust-lang.org/) |
| Tokio | Rust 源码根目录，`cargo tree -i tokio --manifest-path pilot/gateway/Cargo.toml`。 | Gateway 超时由 Tokio 控制。子进程和 I/O 结束条件见源码。MIT。 [Tokio](https://tokio.rs/) |
| Tauri 2 / React / TS | Windows 构建机执行 `npm.cmd --prefix offline/ui run build`，启动 release EXE。 | 若空屏先检查自定义协议、加载器、WebView2 以及 IPC 回执。许可和实际版本见 SBOM。 [Tauri](https://v2.tauri.app/) |
| MCP | Windows 试点运行 `agentos-pilotd.exe gateway-start`，在 Studio 调用 `runtime.health`。 | 401 查 Host 凭据，403 查 Origin，工具拒绝查白名单。服务只监听 loopback。rmcp 3.13.0 / Apache-2.0。 [MCP](https://modelcontextprotocol.io/) |
| eBPF / libbpf / CO-RE | Linux 执行 `uname -r` 和 `test -r /sys/kernel/btf/vmlinux`。 | BTF 检查属于兼容预检。详细权限和许可证先看 P0 原实验。试点 Core 不含探针。 [内核 BPF 文档](https://docs.kernel.org/bpf/) |
| Uprobe / Uretprobe | Linux 自有样本运行 `readelf -s ./owned-fixture`。 | 查符号是否裁剪、ABI、架构和样本哈希。0.2 未重新开展特权实验。 [内核文档](https://docs.kernel.org/trace/uprobetracer.html) |
| LD_PRELOAD / ELF / glibc | Linux 自有样本运行 `readelf -d ./owned-fixture`。 | 首先查看动态链接与依赖路径。P0 为自有样本，0.2 未部署。许可按 glibc 分发文件。 [glibc](https://www.gnu.org/software/libc/) |
| Frida Gum | 在源码根目录用 `rg --files docs/discovery -g '*frida*'` 查看 P0 证据。 | 自有进程和实验版本见对应回执。试点未安装。 [Frida](https://frida.re/) |
| Cheat Engine | 在源码根目录用 `rg --files docs/discovery -g '*cheat-engine*'` 查看 P0 证据。 | 实验仅涉及自有合成内存页，产品不依赖 CE。 [Cheat Engine](https://www.cheatengine.org/) |
| Playwright / CDP | Debian Browser Pack，`node pilot/browser/check.mjs <证据路径>`。 | Chromium headless 143.0.7499.4，Playwright 1.57.0。查看系统库和字体；只给测试 Profile 发送授权页面。Apache-2.0 与 Chromium 多许可证。 [Playwright](https://playwright.dev/) |
| AT-SPI / D-Bus | 已登录 Linux 桌面运行 `busctl --user --list`。 | 没会话总线时采集不成立；0.2 未集成桌面控制。 [AT-SPI](https://gnome.pages.gitlab.gnome.org/at-spi2-core/) |
| Wayland / PipeWire / libei | Linux 用户会话运行 `printenv XDG_SESSION_TYPE`。 | 查用户会话与门户权限。0.2 未集成桌面模块。 [PipeWire](https://docs.pipewire.org/) |
| Debian RootFS / APT | Debian 试点执行 `dpkg-query -W` 和 `apt-cache policy`。 | Core 基线来源锁见 `offline/base.lock`，许可证见 Debian copyright。浏览器依赖按在线安装批次记版本。 [Debian](https://www.debian.org/) |
| WSL 2 | Windows 运行 `wsl.exe --list --verbose`。 | 同名发行版冲突时不要覆盖。检查 WSL、虚拟化权限和用户绑定。 [WSL](https://learn.microsoft.com/windows/wsl/) |
| VMware | Windows 已安装 Workstation 时执行 `vmrun.exe -T ws list`。 | 需要本机 VMware 安装及支持虚拟化。许可证由供应商提供。本机未检测到。 [Broadcom](https://techdocs.broadcom.com/) |
| VirtualBox | Windows 已安装时执行 `VBoxManage.exe --version`。 | 7.2.20 测试 VM 实际启动和关闭。Core 的正式路径仍为 WSL。GPL 与供应商组件按发布条款。 [VirtualBox](https://www.virtualbox.org/) |
| Hyper-V | Windows PowerShell 执行 `Get-VM`。 | 角色存在、当前账号管理被拒。未改安全或交换机配置。 [Hyper-V](https://learn.microsoft.com/windows-server/virtualization/hyper-v/) |
| Docker / Compose | Fedora 上进入授权合成 ERP Compose 目录执行 `docker compose ps`。 | 核对项目名、镜像摘要和端口，确认 PostgreSQL / MariaDB 后端。许可证逐制品记录。 [Docker](https://docs.docker.com/) |
| ACP / SBOM / Signing | Windows 试点运行 `agentos.exe runtime verify <包目录>`。 | 核对 SHA-256、签名、组件许可、能力匹配及 ERP 版本。变更前保留前一目录。 [SPDX](https://spdx.dev/) |
