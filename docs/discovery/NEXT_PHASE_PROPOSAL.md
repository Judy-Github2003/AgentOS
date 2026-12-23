# 下一阶段最值得投入的三项工作

| 优先级 | 下一步交付 | 验证方法 |
| --- | --- | --- |
| 1 · 可复用的 Rust 业务适配器 | 将单记录读取扩展为受业务角色约束的供应商、商品与采购单接口。公开正式接口可用时走授权 API，页面独有操作走有名称、前态与后态的 UI 工作流。 | 每种角色覆盖允许与拒绝，业务键覆盖不存在、重复、并发提交和超时重试。沿用已测的 UI、API、数据库三方核对方式，验证操作日志和幂等性。[采购结果](P0_PROCUREMENT_FOLLOWUP.md) · [原型](../../adapters/odoo-lab/README.md) |
| 2 · 跨系统与终端的业务契约 | 在已有 PHP、JVM、Go、JavaScript 前端、Android WebView 的样本上，让同一能力输出约定的业务键、状态和权限。将 Windows 原生程序的 UI Automation 与事件采集放到 Windows 适配器。 | 用相同采购业务的固定断言盲测未见实例，分别列出 API、桌面、手机的通过数、失败原因和恢复时间。对搜索、软键盘、附件及不同员工角色扩展实机覆盖。[异构系统](P0_HETEROGENEOUS_FOLLOWUP.md) · [实体手机](P0_ANDROID_DEVICE_FOLLOWUP.md) |
| 3 · Rust 事件关联和开销评估 | 连接单调时钟、启动身份、命名空间、cgroup、浏览器会话和业务关联 ID。探针默认只记录必要元数据。 | 同一业务操作安排相邻操作与无关进程作对照。核对成功、缺失、误归属和每类分位数，加入高负载与不同构建。能否观察 Windows Desktop 以当前后端与运行验证为准。[内核实验](P0_KERNEL_FOLLOWUP.md) · [跨引擎证据](P0_CROSS_ENGINE_FOLLOWUP.md) · [性能基准](P0_PERFORMANCE.md) |

本次 WSL2 已运行五类自有探针和隔离的 Linux ERP。需要指定内核版本、独立虚拟化对照或其他宿主内核时，再使用完整 Fedora VM。工程主体优先 Rust。已验证的 glibc 变参和 ELF 符号版本边界采用薄 C 层。现有实测没有需要额外引入 Zig 的环节。
