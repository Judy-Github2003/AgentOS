# AgentOS Discovery Lab · P0 验收

2026-12-11，本机 Windows 11 Pro 与 Fedora 45 WSL2。**只读盘点已完成，独立 ERP 已运行，真实 Odoo 联系人的测试写入与独立核验通过。整份 P0 状态为部分通过。** 技术上可行的范围是本机、所列版本、专属账号和这一条合成业务记录。

## 验收清单

| 任务书验收项 | 判定 | 证据和边界 |
| --- | --- | --- |
| 本机环境、代码与 Git 基线 | 已完成 | [环境](P0_ENVIRONMENT_BASELINE.md) · [基线](P0_REPOSITORY_BASELINE.md)。旧原型 12 项 MCP、52 次历史调用，另立本次分支。 |
| Docker 环境盘点 | 已完成可访问部分 | 共享 Windows Desktop 的本地管道离线，历史容器库存未知。另建的 Fedora 无根 Engine 已取得启动前空库存和启动后的两容器实测。[盘点](P0_DOCKER_INVENTORY.md) |
| 确认 WSL 的 eBPF 可用性 | 部分通过 | 可读 BTF；普通账号申请匿名 Ring Buffer 被拒，仅 CAP_BPF 时创建 64 KiB 映射成功。另一项固定 BPF_PROG_TEST_RUN 实验发出一个标记，用户态恰好读到一次。真实系统事件的附着和交付仍需逐项验证。[收发回执](evidence/ringbuf-selftest.json)。[内核证据](P0_EBPF_CAPABILITY.md) |
| 核心组件技术与许可证 | 已形成研究选型 | 核实上游软件、协议、系统包、许可和分发边界，逐组件标运行状态。未形成商业出货制品。[研究](P0_COMPONENT_RESEARCH.md) · [矩阵](P0_COMPONENT_MATRIX.md) · [许可](P0_LICENSE_AUDIT.md) |
| 独立 ERP 与 Linux Chromium 访问 | 已通过 | Odoo、PostgreSQL 各有自己的容器限额，Web 只发布回环端口。Linux 浏览器成功登录独立测试库。[实验入口](P0_ERP_LAB.md) |
| Playwright 结构化观察 | 已通过 | 标签/角色定位、首次查询、创建、修改、新上下文登录后读回，移动视口触摸复核。移动首次沿用桌面入口超时，调整后通过。[黑盒记录](P0_SYSTEM_DISCOVERY.md) |
| 自有程序的 eBPF 系统事件 | 部分通过 | Rust 样例固定的进程内自证与 Ring Buffer 能力有独立实测；任务书 A 要求的进程生命周期、文件、网络等逐类内核交付仍缺完整证据。[探针](P0_PROBE_RESULTS.md) |
| Uprobe / Uretprobe | 未达到全项 | 具名函数每次应调用三次。入口/返回的具体后端计数、实测权限和未取得的字段以上述探针记录为准。[探针](P0_PROBE_RESULTS.md) |
| LD_PRELOAD | 部分通过 | 对自建 C 调用方及 Rust 专用 ABI，确认进程局部库替换、生效后 3/3 返回一致、下次启动恢复。四种 libc I/O 包装与并发正确性尚待验收。[探针](P0_PROBE_RESULTS.md) |
| Frida 与内存分析可行性研究 | 资料核查已完成 | 已核上游和授权，独立列出运行时验证状态。自有数据结构通过程序内断言，Frida 与外部内存扫描未运行。[许可](P0_LICENSE_AUDIT.md) · [实测范围](P0_PROBE_RESULTS.md) |
| ERP 黑盒报告、行为时间线与业务写入 | 已通过所列业务 | 一条实验联系人，新建、更新、重复查询及独立会话读回，冻结前记录通过 SHA-256 锁定。第二轮只读 SQL 符合两项预期，正式 RPC 也取得同一记录。[行为时间线](P0_BEHAVIOR_TIMELINE.md) · [准确性](P0_DISCOVERY_ACCURACY.md) · [系统说明书](systems/ODOO_DISCOVERY.md) |
| 第一版 Rust MCP、速度基准 | 只读接口及单项读任务已验证 | `odoo_lab_read_contact` 绑定单库与单条合成记录，官方客户端列工具、调用、拒绝额外目标均已验证。四条路线各 30 次，截图/OCR 读回全错。[Rust 工程](../../adapters/odoo-lab/Cargo.toml) · [四路线基准](P0_PERFORMANCE.md) |
| 组件选型和下一阶段计划 | 已交付 | [三项研发工作](NEXT_PHASE_PROPOSAL.md)与[性能结果](P0_PERFORMANCE.md)。 |

## 本次可复核的业务结论

Odoo 19.0.20261203 的实验库 `agentos_lab` 有一条名称为 `AgentOS P0 Vendor 20261211` 的活动联系人，ID 为 6，城市为 `P0 Harbor`。冻结前的两项断言是该名称的活动匹配数等于 1、城市一致。库中没有 `supplier_rank` 列，采购身份、采购单和附件均未验收。[第二轮只读回执](evidence/odoo-independent.json) · [正式接口回读](evidence/official-api-read.json)

本次 Windows 和 Fedora 浏览器的职责不同。Windows 只复核实验端口和 HTTP 响应，真正的桌面/移动语义流程都在 Fedora Chromium 中运行。移动结果来自 Linux Chromium 的触摸视口模拟。实机手机、嵌入式 WebView、PHP/Java/Go ERP 和 Vue/React 特定版本仍需各自的独立样本。

本机 Fedora 已足以承载用户级独立容器、同内核 PID/cgroup 对照、沙箱浏览器和 Rust 工具。是否需要完整 Fedora VM 取决于具体附着路径的复测结果和目标所属的内核。Windows 原生程序的控件树与系统事件应由 Windows 适配器采集。
