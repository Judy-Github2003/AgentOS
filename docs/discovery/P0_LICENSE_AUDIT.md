# P0 内核与诊断组件许可证核查

> 后续在隔离实验室运行了 wleeaf 1.3.1 原装 CLI 和 Frida Gum 17.31.1 自有进程样例。原始研究表中的“未引入”描述首次盘点时的状态。此次使用范围是实验室验证，商业产品未打包上述制品。[运行时证据](P0_DIAGNOSTIC_TOOLS_FOLLOWUP.md)

核查日期为 2026-12-11。此表支持研究选型和制品规划。**建议先选 Aya，保留 libbpf-rs 加 libbpf 的备选路线。bpftool、bpftrace 适合实验室诊断。商业 ERP 适配器无需随包携带 Frida 或内存分析工具。**

上游版本对应官方发布标签、官网稳定版或已发布的具体 crate。许可依据优先使用该标签的源码文件。Fedora 安装记录作为本机证据单列。第三方重实现的代码来源声明属于项目自述。浏览器、桌面、容器及 ERP 候选的组件资料另见 [组件矩阵](P0_COMPONENT_MATRIX.md)。

| 对象与版本 | 商用、修改和再分发条件 | P0 取舍及依据 |
|---|---|---|
| Aya 用户态 crate **0.16.0** | 可选择 MIT 或 Apache-2.0。MIT 要求在副本或主要部分保留版权和许可声明。采用 Apache-2.0 时应随分发保留许可证、适用声明和修改标记。锁定依赖另计。 | 优先评估纯 Rust 用户态加载器。仓库各 crate 分别发版，不能用本行版本代指内核侧 crate。[版本与依赖](https://docs.rs/crate/aya/0.16.0) · [上游许可声明](https://github.com/aya-rs/aya#license) |
| libbpf **v1.8.0**，libbpf-rs **v0.27.2** | 两者均为 LGPL-2.1-only OR BSD-2-Clause。选 BSD 路径可商用、修改和再分发，源码和二进制分发分别保留版权、条件和免责说明。其他捆绑库、头文件和构建输入需分别核对。 | 需要成熟 C 实现或现成 CO-RE 构建路径时，用 Rust 调用稳定 C 边界。Fedora 本机装有 libbpf 1.7.0，兼容性须基于实际构建组合验证。[libbpf 发布](https://github.com/libbpf/libbpf/releases/tag/v1.8.0) · [libbpf LICENSE](https://raw.githubusercontent.com/libbpf/libbpf/v1.8.0/LICENSE) · [Rust 发布](https://github.com/libbpf/libbpf-rs/releases/tag/v0.27.2) · [Rust workspace 许可](https://raw.githubusercontent.com/libbpf/libbpf-rs/v0.27.2/Cargo.toml) |
| Linux eBPF、BTF、CO-RE、tracepoint、uprobe、ring buffer、cgroup | BTF 是元数据格式，CO-RE 是根据目标类型信息重定位的机制。内核实现、加载器、发布给客户的 BPF 对象各有许可边界。Linux 上部分 helper 或程序类型要求 BPF 程序采用 GPL 兼容许可，用户态加载器可独立选择适用许可。 | 无统一的“CO-RE 软件版本”。记录运行内核、BTF、加载器及具体 BPF 对象。程序内的许可证声明应与实际授权一致。[内核授权说明](https://docs.kernel.org/bpf/bpf_licensing.html) · [BTF 规范](https://docs.kernel.org/bpf/btf.html) · [CO-RE 说明](https://docs.kernel.org/bpf/libbpf/libbpf_overview.html) · [Uprobe 文档](https://docs.kernel.org/trace/uprobetracer.html) |
| bpftool **v7.8.1** | 上游声明 GPL-2.0-only OR BSD-2-Clause，可选择 BSD 路径并遵守相应通知义务。具体二进制如包含其他组件，还需检查其许可证和构建选项。 | 保持独立诊断 CLI。本机 PATH 缺少该工具。[发布标签](https://github.com/libbpf/bpftool/releases/tag/v7.8.1) · [README 许可原文](https://raw.githubusercontent.com/libbpf/bpftool/v7.8.1/README.md) |
| bpftrace **v0.27.1** | 主项目 Apache-2.0，允许商业使用、修改、再分发，发布时按许可保留文本、适用 NOTICE 和修改声明。预编译包内的 LLVM 等依赖按制品另审。 | 仅作为实验室诊断对照，本机 PATH 缺少该工具。[发布标签](https://github.com/bpftrace/bpftrace/releases/tag/v0.27.1) · [许可证](https://raw.githubusercontent.com/bpftrace/bpftrace/v0.27.1/LICENSE) |
| glibc **2.44** | 许多库文件采用 LGPL-2.1-or-later，软件包还含单独授权或带例外条款的文件。可商用、修改和再分发；实际随包交付库时，按适用条款处理相应源码、归属以及修改库后重链接或替换的条件。静态链接须单独评估。 | 优先使用目标系统自带动态库。Fedora 确认 `glibc-2.44-1.fc45` 的 x86_64 与 i686 RPM 已安装。POSIX/glibc ABI 可作为局部采用 C 的候选原因。[GNU 稳定版本](https://sourceware.org/glibc/) · [GNU 许可原文](https://sourceware.org/glibc/manual/latest/html_node/Copying.html) · [2.44 逐文件授权交叉核对](https://sources.debian.org/src/glibc/2.44-1/debian/copyright) |
| Frida **17.31.1** | Core 和 Gum 公布 wxWindows Library Licence 3.1，含二进制分发例外，覆盖范围受复制来的代码、修改和模块条款约束。Gum 另列第三方版权许可。 | 保留上游能力研究。若日后确需分发，应按发布版实际 submodule 提交、绑定库和制品核对相应条款与例外。[发布标签](https://github.com/frida/frida/releases/tag/17.31.1) · [Core COPYING](https://raw.githubusercontent.com/frida/frida-core/main/COPYING) · [Gum COPYING](https://raw.githubusercontent.com/frida/frida-gum/main/COPYING) |
| 官方 Cheat Engine，Windows/macOS **7.7**，Linux **7.7.1** | 官网限制为私人和教育用途；源码维护者公开说明个人使用、无公开发布许可。未取得适用于本项目的商业修改或再分发授权。 | 排除商业产品集成。官网下载另列 CEServer。GitHub 的最新 release 仍显示 7.5，交付版本以官方下载页区分平台。[平台下载页](https://www.cheatengine.org/downloads.php) · [官网用途说明](https://www.cheatengine.org/) · [维护者说明](https://github.com/cheat-engine/cheat-engine/issues/3339) · [官方仓库](https://github.com/cheat-engine/cheat-engine) |
| 独立项目 wleeaf/cheat-engine-linux **v1.3.1** | 作者声明为独立 C++/Qt6 重实现。该项目自身 MIT 可商业使用、修改、再分发，保留版权及许可通知；内含 Lua 的 MIT 通知另附。Qt 和其他依赖按模块及链接方式另审。 | README 记载原生 Linux 和 MCP 支持，P0 完成文档核实。源码独立性、第三方来源及制品合法性尚未独立审计。实验室与产品均未引入此项目。[版本](https://github.com/wleeaf/cheat-engine-linux/releases/tag/v1.3.1) · [该版本许可证](https://raw.githubusercontent.com/wleeaf/cheat-engine-linux/v1.3.1/LICENSE) · [该版本 README](https://raw.githubusercontent.com/wleeaf/cheat-engine-linux/v1.3.1/README.md) · [Qt 模块许可](https://www.qt.io/development/open-source-lgpl-obligations) |

## 正式出货前仍需核对的制品

以实际发布包为边界，分别记录 Rust 锁文件中入包的依赖、动态或静态链接的原生库、随包工具、BPF 对象及容器内软件。保留版本、来源、修改记录与对应通知，对选用 LGPL/GPL 的制品确认其源码和链接义务。若组件仅在开发主机运行，应在交付清单中注明，避免把研究版本误写成客户安装版本。

现已对本次 Rust MCP 的 Cargo.lock 做具体机器核对：x86_64-unknown-linux-gnu 目标正常和构建依赖合计 117 个不重复的第三方包版本，均有 manifest 许可声明。其中 18 个声明 Unicode-3.0，另有 2 个将其与其他许可组合。清单覆盖直接及传递依赖，以名称和版本去重；逐制品版权通知、原生系统库和最终分发内容仍需核实。[锁定依赖与声明](evidence/rust-dependency-licenses.json)。其余技术核查以公开条款、发布页和 Fedora 安装记录为证。尚无 AgentOS Discovery 商业制品可供逐文件或逐二进制验收。
