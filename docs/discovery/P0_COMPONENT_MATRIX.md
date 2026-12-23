# P0 桌面、浏览器与 Rust 组件矩阵

> 异构业务系统和 Android 原生 WebView 的后续实测收录于[业务技术栈矩阵](P0_HETEROGENEOUS_FOLLOWUP.md)和[实机回执](P0_ANDROID_DEVICE_FOLLOWUP.md)。

核查日期为 2026-12-11（北京时间）。本机栏采用 FedoraLinux-45 的 RPM 查询结果。历史实测来自同仓库的 GTK 3 样例和 Python MCP 服务。未测表示本轮没有执行该组件的功能验收。上游发布版、发行包、实际运行的二进制分别记录。

## 桌面与会话

| 组件和上游版本 | 本机盘点与选择 | 接口与获取入口 | 最小权限、开销因素及验收 |
| --- | --- | --- | --- |
| AT-SPI2 2.62.2 | `at-spi2-core-2.62.2-1.fc45`。复用既有控件树和事件实现 | Fedora 包 `at-spi2-core`；C libatspi/GObject、Python GI/pyatspi、Rust atspi 通过 D-Bus | 需同一隔离会话的无障碍总线，控件由应用导出。树深度、节点数和 IPC 次数影响读取耗时。用已知 GTK 窗口核对标签、文本变更、事件顺序和实例隔离。原型已测，Rust 调用端待测。[发布](https://download.gnome.org/sources/at-spi2-core/2.62/) · [Rust 接口](https://docs.rs/atspi/latest/atspi/) |
| D-Bus 参考实现 1.16.6 | `dbus-1.16.2-6.fc45`。保留独立 session bus | Fedora 包 `dbus-daemon`；C libdbus/GDBus、Python GI、Rust zbus | 使用测试用户 session bus，遵循各服务策略。测一次订阅、已知信号和跨实例不可见，记录消息往返及到达率。历史桌面原型已覆盖会话隔离。[发布](https://dbus.freedesktop.org/releases/dbus/) · [Rust 接口](https://docs.rs/zbus/latest/zbus/) |
| Wayland 1.26.0 | `libwayland-client-1.26.0-3.fc45`。保留显示协议支持 | Fedora 包 `libwayland-client`；C client API、Rust wayland-client；合成器另计 | 连接测试账户的显示套接字。验证自有窗口是否正常显示，记录首次显示延迟；控件语义另从 AT-SPI 验收。该路径未测。[发布](https://wayland.freedesktop.org/releases.html) · [Rust 接口](https://docs.rs/wayland-client/latest/wayland_client/) |
| PipeWire 1.6.12 | `pipewire-1.6.12-1.fc45`。用于确有图像需求的场景 | Fedora 包 `pipewire`；C libpipewire，可经 Rust FFI；图形桌面通过 ScreenCast portal 获取授权流 | 需测试会话、兼容 portal 和所选媒体节点授权。对一扇自有窗口核对首帧和终止后释放，记录分辨率、帧率、CPU。WSLg 路径未测。[接口](https://docs.pipewire.org/) · [Fedora 包](https://packages.fedoraproject.org/pkgs/pipewire/pipewire/) |
| libei 1.6.0 | `libei-1.6.0-3.fc45`。按需验证受控输入 | Fedora 包 `libei`；C libei、libeis，Rust 可做小型 FFI；liboeffis 对接 portal | RemoteDesktop portal 与 EIS 服务必须实际提供授权。用自有控件验证一次点击、状态回读和结束会话；记录 input-to-state 延迟。WSLg 未测。[接口](https://libinput.pages.freedesktop.org/libei/api/) · [Fedora 包](https://packages.fedoraproject.org/pkgs/libei/libei/) |
| X11，X.Org Server / Xvfb 21.1.26 | `xorg-x11-server-Xvfb-21.1.26-1.fc45`。复用隔离桌面 | Fedora 包 `xorg-x11-server-Xvfb`；C Xlib/XCB、Rust x11rb，工具仅连接专属 DISPLAY | 使用各实例的 Xauthority。旧原型已验证第二实例凭据遭拒、截图和输入回读；按显示分辨率比较 RSS 和取图延迟。X11 协议版本与 X server 实现版本分别记录。[源码发行包](https://xorg.freedesktop.org/archive/individual/xserver/) · [Rust 接口](https://docs.rs/x11rb/latest/x11rb/) |
| GTK 4.24.2、GTK 3.24.52 | `gtk4-4.24.2-2.fc45`、`gtk3-3.24.52-7.fc45`。GTK 3 是已有基准样例 | Fedora 包 `gtk4`、`gtk3`；C/GI、PyGObject、gtk-rs | 使用测试用户图形会话。历史原型以 GTK 3 验证 Unicode 写入、回读及按钮行为；GTK 4 的对象树与事件需重验。比较相同控件数量、独立实例条件下的操作延迟。[稳定版](https://www.gtk.org/) · [Rust 接口](https://gtk-rs.org/) |
| Qt 6.12.1 | `qt6-qtbase` RPM 未安装。列为异构桌面验证对象 | Fedora 包 `qt6-qtbase`；Qt C++、PySide。Rust 工具可经系统无障碍接口访问已导出的控件 | 自有 Qt 样例需测试会话和可访问性后端。核对窗口、标签、按钮和回读结果，再测读取开销。Qt Widgets 和自绘画布分别记录覆盖率。未测。[发布](https://download.qt.io/official_releases/qt/6.12/) · [许可](https://doc.qt.io/qt-6/licensing.html) |
| Wine 11.0 稳定版 | `wine` RPM 未安装。按需作为 Linux 兼容性对照 | Fedora 包 `wine`；运行自有 Win32 测试应用并使用独立测试 prefix | 需普通测试账户和隔离 prefix。观察同一窗口的启动、退出、资源占用和控件可见性。原生 Windows UI Automation 须在 Windows 单独验证。未测。[稳定发布](https://www.winehq.org/news/26) · [候选版本公告](https://www.winehq.org/news/-12) |

## 浏览器与协议

| 组件和版本 | 环境与选择 | 接口与获取入口 | 权限、开销因素及最小验收 |
| --- | --- | --- | --- |
| Playwright 1.66.0 | 官方 Linux 清单列 Debian、Ubuntu。本机 Fedora 私有运行时采用 Ubuntu 24.04 x64 回退构建，已成功完成合成页面、真实 Odoo 联系人表单和独立上下文读回 | 官方绑定为 JS/TS、Python、Java、.NET。版本锁定的发行包与配套浏览器需配对；Rust 调用外部现成服务可保留自研工具语言一致 | 普通用户、独立 browser context 和合成账号。自有 ERP 页面验证 role/label、可操作性等待、重渲染后重新定位和业务结果回读；已实测角色定位、合成页与独立 Odoo 读回。[本机证据](P0_SYSTEM_DISCOVERY.md)。[发布](https://github.com/microsoft/playwright/releases/tag/v1.66.0) · [系统要求](https://playwright.dev/docs/intro#system-requirements) · [绑定](https://playwright.dev/docs/languages) · [定位器](https://playwright.dev/docs/locators) |
| Chromium | 本机 `chromium`、`chromium-headless` RPM 未安装。Fedora 45 发布包 158.0.8127.107-2.fc45；Playwright 1.66.0 自带清单指定 Chromium 160.0.8195.19 | 获取途径分别为 Fedora 包、Playwright 管理的二进制，须登记实际 executable、版本与所属 OS。Chromium 的开发快照另有独立发布节奏 | 使用本机独立 Linux 浏览器 profile，保留自身沙箱。访问本地实验页，读回页面标题、角色树与业务 ID。按浏览器进程树记录 RSS、CPU、启动时间。本机实测 Headless Shell 160.0.8195.19、sandbox 开启；Windows 浏览器和进程树性能另测。[沙箱证据](evidence/synthetic-browser.json)。[Fedora 发布包](https://packages.fedoraproject.org/pkgs/chromium/chromium/) · [Playwright 固定清单](https://raw.githubusercontent.com/microsoft/playwright/v1.66.0/packages/playwright-core/browsers.json) · [Chromium 发布说明](https://www.chromium.org/getting-involved/download-chromium/) |
| CDP 协议 schema 1.3 | 方法与参数随 Chromium build 变化。本地能力待与运行版本核对 | 浏览器自带协议，无单独运行时；Rust 可用 chromiumoxide。锁定浏览器版本和可用 domain/命令 | 仅连接本工具启动的测试浏览器。在自有页面验证 DOM、Accessibility 和限定字段的 Network 元数据，控件改名后重新读取。记录各调用延迟和快照大小。未测。[协议上游](https://github.com/ChromeDevTools/devtools-protocol) · [schema](https://raw.githubusercontent.com/ChromeDevTools/devtools-protocol/master/json/browser_protocol.json) |
| 微软 Playwright MCP 0.0.87 | 官方标签要求 Node.js ≥20，固定 Playwright 1.66.0-alpha-2026-12-10。与上表稳定版是两个测试组合 | 上游 `@playwright/mcp` 包；Rust 用 rmcp stdio 客户端驱动。运行记录要带服务、Playwright、浏览器三个实际版本 | 测试用户权限。只向隔离上下文提供合成账号，获取测试页的结构化快照，核对可见角色与名称，记录请求往返、快照大小和本地资源。未测。[发布清单](https://raw.githubusercontent.com/microsoft/playwright-mcp/v0.0.87/package.json) · [上游](https://github.com/microsoft/playwright-mcp) |
| Rust chromiumoxide 0.9.1 | Chromium/CDP 原生候选；MSRV 1.85。Fedora Linux 运行能力待测 | Cargo crate `chromiumoxide`；使用测试进程的浏览器端点。与 Playwright 对照的语义定位和等待策略需独立验收 | 获取自有测试页的目标控件，等待页面真实状态变化，显式检查目标唯一性和结果。记录选择器重试次数与往返。未测。[crate 清单](https://raw.githubusercontent.com/mattsse/chromiumoxide/main/Cargo.toml) · [API](https://docs.rs/chromiumoxide/latest/chromiumoxide/) |
| Rust fantoccini 0.22.2 | W3C WebDriver 备选，MSRV 1.88；需与浏览器兼容的 driver | Cargo crate `fantoccini`，浏览器驱动另取。适用于需要第二浏览器验证的路线 | 本机测试会话和匹配的 driver。创建会话、定位、读回、释放；记录会话创建与查找延迟。未测。[crate 清单](https://raw.githubusercontent.com/jonhoo/fantoccini/main/Cargo.toml) · [API](https://docs.rs/fantoccini/latest/fantoccini/) |
| 官方 Rust MCP SDK rmcp 3.13.0 | MSRV 1.88。已有 52 次调用出自旧 Python 服务。本次另编译 Rust stdio 服务，由官方 Python MCP 客户端接入 | Cargo crate `rmcp` 的客户端、服务端与 stdio transport；优先复用现有工具契约 | stdio 以启动账户运行。校验工具列表和输入输出契约，执行已知只读查询，并验证目标会话隔离、超时与资源回收。已验证列工具、拒绝越界参数、同一合成联系人读回 30/30；完整协议容错仍待测。[Rust 调用实录](evidence/rust-mcp-read.json)。[清单](https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/Cargo.toml) · [上游接口](https://github.com/modelcontextprotocol/rust-sdk) |

## 异构 ERP 的适配依据

| 目标特征 | 选择与验证 |
| --- | --- |
| PHP、Java、Go、Node.js，厂商有正式接口 | 按厂商接口、版本、租户和测试角色编写 Rust 适配器，选相同供应商查询比较 UI 与 API 的业务 ID。OpenAPI 可作为跨语言契约。浏览器观察到的内部 URL 只登记为候选。[OpenAPI](https://spec.openapis.org/oas/latest.html) |
| 服务端 HTML、Vue、React、原生 JS | 采用用户可见角色、名称、标签及界面结果验证。在 iframe 中定位对应 frame，在公开 shadow root 中核对可访问控件；虚拟列表、重渲染与 closed shadow root 单列覆盖。没有足够证据的后端标为未知。[Playwright 定位器](https://playwright.dev/docs/locators) |
| 移动 H5、嵌入式 WebView | 同一业务任务分别测桌面及移动视口，加入触摸、软键盘相关状态与重排后的结果回读。浏览器模拟验证视口和触摸参数；宿主授权、原生桥接或嵌入行为须在实际宿主另验。[设备模拟](https://playwright.dev/docs/emulation) |
| 样本覆盖 | Odoo 作为首个候选。后续 PHP 样本可用 Dolibarr 及其可启用的正式 REST 模块，Java 样本可用 Apache OFBiz。Go 可用自有 HTTP 夹具验证协议互通，真实 Go ERP 覆盖需另有样本和证据。[Dolibarr](https://github.com/Dolibarr/dolibarr) · [REST 模块](https://wiki.dolibarr.org/index.php/Module_Web_Services_API_REST_%28developer%29) · [OFBiz](https://ofbiz.apache.org/) |

## 商用与分发

| 组件 | 已核条款与采用条件 |
| --- | --- |
| AT-SPI2 和 GTK | 核心 libatspi 与 GTK4 文档标 LGPL-2.1-or-later。允许商业使用、修改与分发，捆绑时保留通知及适用许可，提供库及其修改的对应源码，并按实际链接方式满足替换或重新链接条件。[libatspi 源文件许可](https://raw.githubusercontent.com/GNOME/at-spi2-core/main/atspi/atspi-accessible.c) · [GTK API 许可](https://docs.gtk.org/gtk4/) |
| D-Bus 参考实现 | AFL-2.1 或 GPL-2.0-or-later；商用及分发按选用许可履约，AFL 还有署名与专利条款。Rust zbus 属独立实现，锁定版本后单审。[官方说明](https://dbus.freedesktop.org/doc/dbus-faq.html) · [源文件许可](https://dbus.freedesktop.org/doc/api/html/dbus-sysdeps_8c_source.html) |
| Wayland、libei、X11 | Wayland MIT/Expat、Fedora 标注 libei 为 MIT，允许商用、修改和分发，保留版权及许可。X.Org 是多组件发行物，常用 X/MIT、BSD 等，逐文件或逐包核对。[Wayland](https://wayland.freedesktop.org/faq.html) · [libei 包](https://packages.fedoraproject.org/pkgs/libei/libei/) · [X.Org 条款](https://www.x.org/archive/current/doc/xorg-docs/License.html) |
| PipeWire | 核心 MIT。上游明确列出 libspa-alsa 等插件的 LGPL 以及 libjackserver.so 的 GPL2 情况。商业封装需按实际交付插件清单保留通知、履行对应源码义务。[上游许可](https://raw.githubusercontent.com/PipeWire/pipewire/master/LICENSE) |
| Qt、Wine | Qt 可用商业许可，也可按模块选择 LGPLv3/GPLv3，部分模块仅有 GPL 或商业路径，并有单独第三方条款。Wine 为 LGPL-2.1-or-later，可商用和修改，若分发库则履行相应源码和修改义务。目标应用的许可独立核对。[Qt](https://doc.qt.io/qt-6/licensing.html) · [Wine](https://raw.githubusercontent.com/wine-mirror/wine/master/LICENSE) |
| Chromium、CDP | 两者主许可证为 BSD-3-Clause，允许商用、修改和分发，须保留版权与免责声明并遵守名称使用限制。浏览器二进制另含第三方组件，需按交付构建汇总 notices。[Chromium](https://raw.githubusercontent.com/chromium/chromium/main/LICENSE) · [CDP](https://raw.githubusercontent.com/ChromeDevTools/devtools-protocol/master/LICENSE) |
| Playwright、Playwright MCP、rmcp | Apache-2.0。允许商业使用、修改和再分发；提供许可证，保留适用声明，标记修改，为随附 NOTICE 的分发物保留所需内容。浏览器、Node 和依赖单核。[Playwright](https://raw.githubusercontent.com/microsoft/playwright/main/LICENSE) · [Playwright MCP](https://raw.githubusercontent.com/microsoft/playwright-mcp/v0.0.87/package.json) · [rmcp](https://raw.githubusercontent.com/modelcontextprotocol/rust-sdk/main/Cargo.toml) |
| chromiumoxide、fantoccini | 二者均为 MIT OR Apache-2.0；分发时选定许可并满足相应通知或修改标记义务，另核 Cargo.lock 所列实际依赖。[chromiumoxide](https://raw.githubusercontent.com/mattsse/chromiumoxide/main/Cargo.toml) · [fantoccini](https://raw.githubusercontent.com/jonhoo/fantoccini/main/Cargo.toml) |

## 历史基准与本轮验收范围

旧 GTK 3 样例有 20 个正式样本，读取控件树 P50 为 19.603 ms、P95 为 23.814 ms。结果适用于该样例的 Python MCP 路线。本轮浏览器实测见 [ERP 黑盒记录](P0_SYSTEM_DISCOVERY.md)与[性能记录](P0_PERFORMANCE.md)。核查版本、初始 RPM 盘点和后来安装的私有运行时分别列出。[旧原型验收](../archive/linux-desktop/P0_ACCEPTANCE.md) · [既有性能基准](../archive/linux-desktop/BENCHMARK_BASELINE.md)

Linux 内核、探针与 Docker 的本机能力及组件许可见配套文件。[eBPF 能力记录](P0_EBPF_CAPABILITY.md) · [Docker 盘点](P0_DOCKER_INVENTORY.md) · [许可证核查](P0_LICENSE_AUDIT.md)
