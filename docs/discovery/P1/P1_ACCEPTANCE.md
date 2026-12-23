# P1 验收

**结论：固定版本、本机隔离环境的业务验收通过。** Odoo 19.0.20261203 和 Dolibarr 24.0.4 均已通过官方接口执行采购、以业务 ID 读回、校验金额和附件，并从同一个 Rust Runtime 对外提供 MCP 与 Python API。以下按任务书的 44 个复选项列出证据。41 项可在指定业务或基础设施上直接复核，3 项底层观察在与业务操作明确配对的自有客户端夹具上成立。生产批准为 false。

## A · Odoo

| 项 | 已实测结果 | 证据 |
| --- | --- | --- |
| A1 Rust 适配器独立运行、A2 MCP 真实调用 | 独立进程与官方 MCP 客户端均完成业务调用，重开进程仍能回放 | [适配器](P1_ODOO_ADAPTER.md) · [MCP](evidence/odoo-mcp.json) |
| A3 供应商身份、A4 商品及采购、A5 附件 | 供应商身份、采购资格、数量 2 × 12.50、税 3.75、总额 28.75、附件 85 字节逐字节核对 | [业务验收](evidence/odoo-acceptance.json) |
| A6 重复请求、A7 并发、A8 超时恢复 | 10 组 × 4 个并发请求，10 组应答丢失只读找回；不同操作达到同状态的反例仍是 UNKNOWN | [业务验收](evidence/odoo-acceptance.json) · [服务停启](evidence/odoo-restart.json) |
| A9 独立核验、A10 角色权限 | 官方普通账号、只读 PostgreSQL 和 ERP 自身权限拒绝均有记录；另有 30 笔单次提交的新写入 | [权限与核验](evidence/odoo-acceptance.json) · [独立写入](evidence/odoo-independent-writes.json) |

## B · Dolibarr

| 项 | 已实测结果 | 证据 |
| --- | --- | --- |
| B1 新实例、B2 探索者隔离 | 独立空库和账户。两个执行者分阶段工作，字段、截图和观察文件在核验前冻结 | [环境](evidence/dolibarr-isolation.json) · [冻结清单](blind/SHA256SUMS.txt) |
| B3 系统地图、B4 业务发现 | 供应商、商品、草稿行、审批、附件和列表出口均可从普通 UI 定位 | [黑盒记录](blind/DOLIBARR_BLIND_DISCOVERY.md) · [字段图](blind/field-map.json) |
| B5 生成适配器、B6 真实业务 | 经已审映射生成 Rust 分派、字段表、MCP 和 SDK；新单可自动创建、批准和读回 | [生成物](../../../adapters/dolibarr-p1/generated/) · [真实回归](evidence/dolibarr-regression.json) |
| B7 独立核验、B8 能力差异 | PO2612-0001 合计 56.25 EUR、税额 0，附件 57 字节；两级原生状态、复合附件寻址及未开放建档均有记录 | [独立核验](evidence/dolibarr-independent.json) · [差异报告](P1_DOLIBARR_BLIND_TEST.md) |

## C · 跨层事件

| 项 | 已实测结果与边界 | 证据 |
| --- | --- | --- |
| C1 Browser、C2 Docker、C3 PID namespace | 两批各 100 次真实订单读取，配对请求与响应、操作标记、容器日志和已核对的 PID 映射 | [复验原始数据](evidence/correlation-repeat-raw.json) |
| C4 eBPF、C5 Uprobe、C6 文件与网络 | **限定通过**。同操作中自有客户端预检的文件、回环连接、函数进入与返回可归属。ERP 服务进程内的函数及数据库写节点未观测 | [逐项范围](P1_EVENT_CORRELATION.md) |
| C7 业务操作 ID、C8 事件丢失、C9 错误归属 | 两批 200 个唯一操作，100 个破坏性回放全部拒绝，缺事件及错进程均有独立对照 | [控制实验](evidence/correlation-controls.json) · [Runtime 时间线](evidence/timeline-integration.json) |
| C10 时钟域 | 同次启动内比较 monotonic，跨域使用操作标记与请求 ID。混入其他启动时钟的回放被拒 | [时间线样例](evidence/correlation-example.json) |

## D · Discovery Engine

| 项 | 已实测结果 | 证据 |
| --- | --- | --- |
| D1 识别组件、D2 选择观察器 | 根据现场进程、镜像、业务接口与浏览器特征识别两种部署，按范围调用观察器 | [发现过程](P1_SYSTEM_DISCOVERY.md) |
| D3 行为时间线、D4 系统说明书 | 角色受限的时间线读取和每个实例自动生成的说明书 | [时间线](evidence/timeline-integration.json) · [Odoo 说明书](maps/odoo-p1.md) · [Dolibarr 说明书](maps/dolibarr-p1.md) |
| D5 能力目录、D6 来源证据 | 能力带适用版本、部署、来源回执和验证状态，可标为需要重新验证 | [Odoo 注册表](evidence/registry-odoo-p1.json) · [Dolibarr 注册表](evidence/registry-dolibarr-p1.json) |
| D7 生成原型、D8 独立测试 | 冻结资料、校准映射、机器生成物及实际 Python/MCP/ERP 回归可分别复核 | [生成检查](evidence/dolibarr-codegen.json) · [独立集成](evidence/gateway-dolibarr-p1.json) |

## E · 性能与安全

| 项 | 已实测结果 | 证据 |
| --- | --- | --- |
| E1 四路线、E2 分位数、E3 字段正确率、E4 资源 | 两套 ERP 四路线各 25 笔，200/200 请求成功、400/400 字段正确。附 CPU、RSS、独立写入延迟及五种观察配置的开销 | [性能报告](P1_PERFORMANCE.md) |
| E5 权限隔离、E6 幂等性、E7 操作审计 | 注册门控、普通角色权限、SQLite 唯一键、只读核对、拒绝记录和有序事件均经测试 | [网关测试](evidence/gateway-odoo-p1.json) · [异常协议测试](evidence/runtime-integrity.json) · [真实断线恢复](evidence/dolibarr-loss.json) |
| E8 生产边界 | 业务测试仅对两个固定 loopback 实例执行。生产批准为 false；原有 P0 Rust 与 Desktop MCP 保留并独立回读 | [安全模型](P1_SECURITY_MODEL.md) · [旧桌面契约](evidence/p0-desktop-compatibility.json) |

如验收目标要求证明真实 ERP 内部每次数据库写入所对应的函数、文件或网络事件，C4–C6 的现有证据范围不足，应保留为待验证。两个数据库的只读核对独立证明最终业务状态。生产部署、多机账本容错和其他技术栈的适用性列于[限制](P1_LIMITATIONS.md)与[下一阶段建议](P2_PROPOSAL.md)。
