# AgentOS Business API · agentos.p1.v1

[已实测] Linux 本地 JSONL API 由 `agentos-business-runtime --jsonl` 提供。每行一个 UTF-8 JSON 请求和一个响应，最大请求 4 MiB。每个进程由部署方绑定租户 `lab`、ERP 实例、服务角色和适配器。两个客户端共享相同的业务处理、错误和账本。[Rust 契约](../../../runtime/src/contract.rs) · [真实集成](../../../tests/p1_gateway.py)

```json
{"tool":"purchase_order.create_draft","arguments":{"supplier_id":1,"lines":[{"product_id":1,"quantity":3,"unit_price":18.75,"tax_rate":0}]},"context":{"tenant_id":"lab","erp_instance_id":"dolibarr-p1","operation_id":"demo-po-001","idempotency_key":"demo-po-001","expected_state":"absent"}}
```

| 工具组 | 语义 |
| --- | --- |
| `erp.capabilities`, `system.capabilities` | 已部署后端实际声明的工具、版本、Runtime 工具和实验注册状态 |
| `system.discover`, `system.map` | 刷新及读取本实例的观察画像 |
| `supplier.*`, `product.*` | 按本实例的检索语义查询和核验。Odoo 另提供合成供应商及商品创建 |
| `purchase_order.create_draft/get/confirm/verify` | 创建草稿、按键读取、角色审批、复算并核对指定金额和状态 |
| `attachment.upload/get/verify` | 上传、下载、逐字节验证。Dolibarr 按订单和文件名寻址，Odoo 按附件 ID |
| `operation.status/reconcile` | 查本角色持有的操作。对不确定结果以原业务引用只读核对 |
| `workflow.execute/status/verify/replay` | 执行一项已注册能力、查看账本、重验 ERP 后置条件或重放已记账结果 |
| `event.subscribe/read/wait` | 查看业务账本分页，游标为最后一条序号，等待至多五秒 |
| `event.timeline` | 按操作 ID 读取已发布的跨来源元数据时间线，并检查角色和实例 |

写成功返回 `ok:true`、原始业务结果 `result`、`operation_id` 和 `state`。失败带 `ok:false`、机器码与经过筛选的说明。网关的 `unsupported`、`forbidden`、`needs_revalidation`、`idempotency_conflict`、`unknown` 可与 ERP 的大写业务错误码区分。一般采购动作使用具体的 `create_draft`，附件使用 `attachment.*`。未实现的文档解析、纠正与校验名称会得到明确的 unsupported。

## 幂等和故障恢复

- 写操作需要 operation ID、幂等键、预期状态，以及已绑定的租户和实例。相同键绑定工具、参数、预期状态及角色。改变参数会冲突。
- 同键并发按文件锁串行。SQLite 唯一约束保护键及操作 ID，同一键改用不同操作 ID 会返回冲突。分阶段事件与状态在事务中更新。每个实例独立账本，注册表绑定该账本的唯一标识。恢复时需要同一业务时点的 ERP、SQLite 备份与注册表。只有同一身份但早于业务提交的旧备份仍可能遗漏最近的写入。
- `UNKNOWN` 不触发再次写入。先调用 `operation.reconcile`，允许以稳定引用、数据及完成标记寻找结果。记录缺失或别的操作达到相同状态时会保留不确定性。
- Odoo 待核对状态为 `draft` 或 `purchase`，Dolibarr 包括 `draft`、`validated`、`approved`。测试库税率配置分别为 15% 和 0%。搜索与确认等原生能力差异见适配器报告。

[已实测] 两个实例绑定冲突、无权限写入、丢响应、跨角色账本读取、附件内容不符各有回归。原始样本分别见 [Odoo](evidence/odoo-acceptance.json) 和 [Dolibarr](evidence/dolibarr-regression.json)。外部 ERP 事务和本地 SQLite 之间存在提交窗口，分布式 exactly-once 属于本次保证之外。
