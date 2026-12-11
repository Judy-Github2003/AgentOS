# Discovery P0 · 技术路线与组件选型

> 后续已运行五项自有探针，供应商、商品、采购单及附件已使用独立证据核验。下文为选型时的资料和初次实测状态。[探针](P0_PROBE_RESULTS.md) · [采购闭环](P0_PROCUREMENT_FOLLOWUP.md)

## ERP 接入以实际开放面为准

一个目标分别记录后端、前端、使用终端、正式接口和测试账号能做的业务。后端可未知。例如同一个“查询供应商”的 Rust 能力，在有正式 API 时凭测试角色查接口；只有网页时按角色和标签搜索并读回同一个供应商编号；内嵌移动页面另记原生控件、网页控件和键盘/文件选择器之间的切换。每个组合登记产品版本、实际授权、可复现步骤和结果。[异构样本与浏览器矩阵](P0_COMPONENT_MATRIX.md)

| 对目标已知什么 | 首选验证 | 可交付的能力 |
| --- | --- | --- |
| 厂商提供 OpenAPI、REST、RPC、正式 SDK 或 MCP | 在干净测试租户核对接口版本、角色、过滤/分页、失败语义、正式支持范围；和 UI 比对同一业务 ID | 先提供 Rust 只读查询；写入用唯一业务键、已存在检查、执行后独立读回 |
| 只有网页/H5，提交时能看到 XHR/fetch | 记录自己测试操作的请求方法、状态、路径模板和次序，依语义定位和业务回读判断成功 | 可交付具名 UI 工作流；记录内部请求稳定性与权限证据，单独决定能否签订接口契约 |
| PHP 模板、Java 服务、Go 服务、Node.js 或多种技术混合 | 前端可用相同流程测。服务端实现只在第二轮用厂商信息、受权部署清单等独立证据确认 | 业务契约和后端语言解耦。可访问页面、推测框架、已验证后端分别登记 |
| 桌面浏览器、手机浏览器、App 内 H5 | 用同一合成记录测桌面及窄屏触摸，确认折叠菜单、分页、虚拟列表及弹窗。系统选择器、宿主桥与登录交接实机另测 | 逐终端发布已验的能力；WebView 和纯 H5 各有验收范围 |
| 原生 Linux/Windows 界面 | Linux 复用 AT-SPI 会话。Windows 通过明确授权的 Windows UIA 控件和目标窗口确认操作 | 桌面适配器提供树、查找和受限动作。WSL 的 Linux 内核只对所属内核的对象提供证据。[Microsoft UI Automation](https://learn.microsoft.com/en-us/dotnet/framework/ui-automation/ui-automation-overview) |

## 工具语言决策

**新写的工具首选 Rust。** 本次已编译验证 Rust stdio MCP 适配器、自有测试程序、cgroup 采样和 Ring Buffer 检查。C 只用于独立 ABI 对照调用方。临时浏览器操作和跨语言验收使用上游 Python SDK 与实验脚本，现有 Python 原型未移植。 将事件模型、数据脱敏、业务适配、结果核验、MCP stdio 核心和测试驱动放在 Rust。保留原 Python 原型的已验证契约和基准用于对照。上游 ERP 的实现语言、浏览器二进制、发行版服务以及实验用的官方 Playwright 运行时是独立依赖，在交付清单中分别列出。[Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) · [Playwright 支持语言](https://playwright.dev/docs/languages)

| 情形 | 语言与验收条件 |
| --- | --- |
| 能用 Rust | 优先标准库、官方 Rust SDK 或审过的 crate。浏览器可用 Rust 调用微软现成的 Playwright MCP；若生产侧要去掉 Node，单测 Rust CDP 路径的语义、自动等待、重渲染和版本兼容性。 |
| 仅特定边界难以用稳定 Rust 表达 | **优先 C**。典型理由有厂商只交付 C 头文件/库、实验明确需要独立 C ABI 对照、或 glibc 可变参数符号包装。保留小范围 C 边界，调用方、权限决策、事件格式、核验与日志由 Rust 负责。调用已有 C 库无需把整项工具改写成 C。[Rust FFI](https://doc.rust-lang.org/nomicon/ffi.html) |
| 已复现目标平台构建或链接障碍 | **再评估 Zig**，先考察 `zig cc` 作构建工具，与现有 C/Clang 工具链比较目标 ABI、交叉编译、可复现性和产物维护成本。当前没有必须采用 Zig 语言重写的组件。[Zig 工具链](https://ziglang.org/learn/overview/) |

## 内核及原生诊断

| 技术 | 可回答的问题 | 对本项目的限制和最小验证 |
| --- | --- | --- |
| BTF / CO-RE / tracepoint / Ring Buffer | 内核类型、目标任务的进程生命周期、文件及套接字系统事件；Ring Buffer 将小条目传给用户态 | 实际事件名见本机清单。VFS 事件依内核而异，系统调用次数不等于逻辑文件数。要分别验证映射、事件送达、丢失计数、正负对照和时钟域。业务语义另取 UI/应用结果。[内核 BPF](https://docs.kernel.org/bpf/) · [内核 tracing](https://docs.kernel.org/trace/) |
| Uprobe / Uretprobe | 对自有有符号测试函数可对照进入/返回次数及结果。Uprobe 也是 BPF 可使用的用户态附着点 | 版本、Build ID、符号偏移与实际二进制须对应；线程与重入分别配对，优化/内联、剥离符号、JIT、解释器和协程均限制归因。没有自有样本证据时不推导 ERP 业务函数。[内核文档](https://docs.kernel.org/trace/uprobetracer.html) |
| glibc 动态链接 / LD_PRELOAD | 在专用自有动态样例中对照 libc 调用与读回结果 | 静态链接、直接系统调用和 secure-execution 会改变覆盖；最低测试需校验线程/重入、错误码、短读写和前后业务结果一致。仅限该样例的子进程环境。[动态链接器文档](https://man7.org/linux/man-pages/man8/ld.so.8.html) |
| Frida、内存分析 | Frida 的 Interceptor、Stalker、Module、DebugSymbol 和 Memory 分别涉及调用观测、执行轨迹、模块/符号和进程内存；独立内存工具还可分析已知数据结构 | P0 以公开能力与授权为依据；商业 ERP 接入优先使用正式接口、控件树和厂商日志。此类诊断不作为客户侧默认依赖。[Frida Gum](https://frida.re/docs/gum-api/) · [许可证及研究范围](P0_LICENSE_AUDIT.md) |

## 容器与实验对象

Moby Engine 上游 29.10.2、Docker Compose 上游 5.8.1；Windows 本机 CLI 29.9.2、Compose 5.6.1。Moby 与 Compose 主项目按 Apache-2.0 ，允许商业使用/修改/分发并要求附许可和适用通知。Docker Desktop 另有订阅条款。Engine 暴露版本化 HTTP API；Rust 可通过授权的本地 Unix 域套接字访问白名单元数据，ERP 应用容器不持有该 socket。网络、卷、生命周期、日志位置、宿主 PID 需要从实际运行该容器的 Engine 取证。容器 PID 需要同内核、命名空间、进程启动标识与 cgroup 一起解释。运行开销按查询频率和事件量实测。[Moby 发布](https://github.com/moby/moby/releases/tag/docker-v29.10.2) · [Moby 许可](https://github.com/moby/moby/blob/master/LICENSE) · [Compose 发布](https://github.com/docker/compose/releases/tag/v5.8.1) · [Compose 许可](https://github.com/docker/compose/blob/main/LICENSE) · [Engine API](https://docs.docker.com/reference/api/engine/) · [容器和 cgroup](https://docs.docker.com/engine/containers/runmetrics/)

Odoo Community 首测，PostgreSQL 随独立项目运行。Odoo 19.0 社区核心以 LGPL-3.0 为主，模块另核；PostgreSQL 有独立的宽松许可证。ERPNext 的应用许可 GPL-3.0，容器编排项目 `frappe_docker` 许可 MIT，官方将 `pwd.yml` 列为一次性评估配置。运行上游应用、修改并分发上游代码、发布独立客户端分别按实际行为核查义务。Odoo 和 ERPNext 均不能充当 PHP、Java 或 Go 真实后端的验证结果。[Odoo 镜像说明](https://github.com/docker-library/docs/tree/master/odoo) · [Odoo 19 许可](https://github.com/odoo/odoo/blob/19.0/LICENSE) · [PostgreSQL 许可](https://www.postgresql.org/about/licence/) · [ERPNext 许可](https://github.com/frappe/erpnext/blob/develop/license.txt) · [Frappe Docker](https://github.com/frappe/frappe_docker)
