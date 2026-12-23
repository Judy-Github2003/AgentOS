# AgentOS P1 业务执行架构

P1 将同一套采购操作用于 Odoo 和 Dolibarr。调用方选择已经部署的实例及角色，通过 MCP 或 Python 发出业务请求。Rust Runtime 负责权限、幂等、状态恢复和审计。ERP 的官方接口负责提交业务事务。

| 组件 | 运行位置与职责 | 实现 |
| --- | --- | --- |
| MCP Gateway | Fedora 本地 stdio，列举实例实际能力，提供各工具的 JSON Schema | [runtime/src/main.rs](../../../runtime/src/main.rs) |
| Business Runtime | 一个服务进程绑定一个实例和角色，两种入口执行同一段代码 | [runtime/src/service.rs](../../../runtime/src/service.rs) |
| 操作账本 | 每个实例独立 SQLite WAL，业务请求摘要、状态与有序事件持久化 | [runtime/src/store.rs](../../../runtime/src/store.rs) |
| 业务适配器 | 同一请求封装，分别访问 Odoo JSON-RPC 和 Dolibarr REST | [Odoo](../../../adapters/odoo-p1/) · [Dolibarr](../../../adapters/dolibarr-p1/) |
| Discovery 与能力注册 | 合并 Compose、浏览器、版本与回归回执，校验部署指纹 | [系统发现](P1_SYSTEM_DISCOVERY.md) |
| 关联引擎 | Rust 核验操作 ID、请求、进程身份、时钟域和业务主键，导出受角色约束的时间线 | [事件关联](P1_EVENT_CORRELATION.md) |
| 本地客户端 | Python 保持一个 JSONL 子进程，外部控制器通过 MCP 握手与调用 | [SDK](P1_PYTHON_SDK.md) · [MCP](P1_MCP_CONTRACT.md) |

## 同一笔采购如何流转

1. 读者查询并核验供应商和商品。调用方用当前实例的原生 ID 填写采购行。
2. 买方以稳定业务键请求创建草稿。Runtime 锁定该键，在 SQLite 保留操作，核对版本、实际工具与权限。适配器写入 ERP 后读回结果。
3. 审批者以另一操作 ID 确认草稿。Odoo 的完成状态为 `purchase`，Dolibarr 为 `approved`。两者各保留 ERP 原始状态。
4. 读者核对行、金额、税额与附件字节。响应丢失进入 `UNKNOWN`，通过只读业务引用核对。长期无法归属的操作继续保留 `UNKNOWN`。

[已实测] 两套 ERP 上的 SDK/MCP 一致性、同键重放、审计游标、角色隔离及真实采购结果分别见两份回执。[Odoo 集成](evidence/gateway-odoo-p1.json) · [Dolibarr 集成](evidence/gateway-dolibarr-p1.json)

## 标准业务身份

模型覆盖 Supplier、Customer、Product、PurchaseOrder、PurchaseOrderLine、Attachment、BusinessOperation 和 VerificationResult。标准 ID 由租户、实例、实体类型和局部键组成。读取保留 ERP 版本、对象源证据、原生数据及可获得的时间。局部键为复合键时完整保留。没有原生时间或原生键的对象明确标记可用性。运行时核验回执附在读回对象的 `verification_result` 下。Customer 在 P1 中定义了模型，采购工具未开放客户业务。各后端的原生业务字段映射见适配器目录。[机器模型](../../../runtime/business-model.json)

[已实测] 核心 Runtime、两个业务适配器和关联器使用 Rust。Python 用于浏览器实验、注册与回归，少量 JavaScript 用于浏览器观察。详细语言分工及依赖见对应目录，P1 没有引入 Zig。
