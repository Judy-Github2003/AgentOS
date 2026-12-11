---
name: erp-adapter
description: 使用 AgentOS ACP 检查 Odoo 和 Dolibarr 的采购能力。
---

# erp-adapter

1. 以 `acp.list` 查询固定验证版本。用已授权合成 ERP 和绑定角色，保留 P1 操作键。
2. Windows Studio 使用 Tool Playground 调用 `acp.list` 和 `task.start`。写入仅在试点目标且确认授权的情形下执行。
3. 启动后查 `task.events` 与 `task.result`。用官方 API 的独立 reader 复核金额、税和附件。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
