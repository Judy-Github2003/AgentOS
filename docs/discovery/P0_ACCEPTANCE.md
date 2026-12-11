# AgentOS Discovery Lab · P0 验收

2026-12-11，本机 Windows 11 Pro 与 Fedora 45 WSL2。任务书第 13 节列出的 **16 项 P0 条件已逐项达到**。其中两项原本只要求可行性研究，Frida 和内存分析均另外完成了自有程序运行验证。表内每项按原任务单独计数。异构产品和性能基准的覆盖范围另列于表后。

| # | 任务书验收项 | 已取得的证据 |
| ---: | --- | --- |
| 1 | 本机环境盘点 | Windows、Fedora、隔离会话与原型 Git 基线已记录。[环境](P0_ENVIRONMENT_BASELINE.md) · [Git](P0_REPOSITORY_BASELINE.md) |
| 2 | Docker 环境盘点 | Fedora 专用无根引擎与 Windows Desktop 的当前清单均已获取，并在临时容器上核对 Fedora 对 Desktop 进程的可见性。[盘点](P0_DOCKER_INVENTORY.md) · [跨引擎实测](P0_CROSS_ENGINE_FOLLOWUP.md) |
| 3 | eBPF 实际可用性 | Ring Buffer 收发、真实内核事件附着和过滤均有实测，权限和 PID 命名空间有独立记录。[能力盘点](P0_EBPF_CAPABILITY.md) · [运行结果](P0_KERNEL_FOLLOWUP.md) |
| 4 | 核心技术与许可证研究 | 上游版本、语言接口、运行权限、分发边界与实测范围已分别记录。[研究](P0_COMPONENT_RESEARCH.md) · [矩阵](P0_COMPONENT_MATRIX.md) · [许可](P0_LICENSE_AUDIT.md) |
| 5 | 独立 ERP 测试环境 | 专属 Odoo 19.0.20261203 和 PostgreSQL 16.16，回环端口、私有卷和合成数据库。[部署](P0_ERP_LAB.md) |
| 6 | Linux Chromium 访问真实 ERP | 沙箱浏览器在 Fedora 中打开 Odoo 并登录独立测试账号。[浏览器记录](P0_SYSTEM_DISCOVERY.md) |
| 7 | Playwright 结构化页面观察 | 语义定位、等待、重复查询及会话重开后回读均已运行。[黑盒实验](P0_SYSTEM_DISCOVERY.md) |
| 8 | eBPF 自有程序 | 三轮共 111 条内核事件，包含生命周期、文件、回环连接及收发。六个阴性程序均被最终过滤流排除。[内核回执](P0_KERNEL_FOLLOWUP.md) |
| 9 | Uprobe 自有程序 | 在启用帧指针的同源构建上，捕获并逐对核对 9 对入口/返回。原构建的 errno 524 保留。[构建差异与调用序列](P0_KERNEL_FOLLOWUP.md) |
| 10 | LD_PRELOAD 自有程序 | 自有 ABI 中四种调用、四线程、成功与失败路径、恢复和额外阴性进程均已验证。库只服务于主动提供测试 ABI 的夹具。[装载实验](P0_LOADER_FOLLOWUP.md) |
| 11 | Frida 可行性研究 | Gum 17.31.1 五轮嵌入式实验，模块、调用计数、返回值、内存读取和解除 hook 均通过。[Frida 实测](P0_DIAGNOSTIC_TOOLS_FOLLOWUP.md) |
| 12 | 内存分析可行性研究 | Cheat Engine Linux 社区实现 1.3.1 的独立 CLI 完成八项自有页只读检查。[内存工具实测](P0_DIAGNOSTIC_TOOLS_FOLLOWUP.md) |
| 13 | ERP 黑盒探索报告 | 先固定 UI 预期，随后通过独立会话、业务接口与数据库复核。[发现](P0_SYSTEM_DISCOVERY.md) · [准确性](P0_DISCOVERY_ACCURACY.md) |
| 14 | 完整业务行为时间线 | 联系人录入、修改和回读有单调时钟记录。另有登记供应商、询价转采购和附件事件。[时间线](P0_BEHAVIOR_TIMELINE.md) · [采购事件](evidence/procurement-ui-events.json) |
| 15 | 至少一项业务操作经验证 | 两张采购单、同一商品、价税、附件字节，以及重跑去重均完成核验。[采购闭环](P0_PROCUREMENT_FOLLOWUP.md) |
| 16 | 选型和后续研发建议 | 推荐按正式 API、可访问的 UI 以及所属操作系统选择 Rust 适配器。三项研发优先级及边界已列出。[技术选型](P0_COMPONENT_RESEARCH.md) · [后续研发](NEXT_PHASE_PROPOSAL.md) |

## 可实际复查的业务能力

单记录 Rust MCP 已验证对专用联系人 ID 6 的精确读回。Odoo 可以向普通联系人下采购单，供应商等级 0 与正式登记后的等级 1 已独立核对。在 Android 17 的原生 System WebView 上还验证了真正登录后的同一联系人详情页。[Rust MCP](../../adapters/odoo-lab/README.md) · [Odoo 系统说明书](systems/ODOO_DISCOVERY.md) · [实机截图](evidence/android-contact-screen.png)

不同后端和前端按实际业务记录单独验收。原始四路线在同一 Odoo 联系人上各运行 30 次。采购整单、冷客户端和低层探针分别说明计时边界、失败及样本分母。[异构产品与技术栈](P0_HETEROGENEOUS_FOLLOWUP.md) · [React 库存页面](P0_REACT_FOLLOWUP.md) · [性能结果](P0_PERFORMANCE.md)

此结论覆盖实验实例和明确列出的操作。更换企业产品、租户、角色、系统镜像、二进制构建或 WebView 宿主时，仍需按相应证据核验。
