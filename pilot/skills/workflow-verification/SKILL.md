---
name: workflow-verification
description: 核验跨 Host 异步采购结果和 UNKNOWN 恢复。
---

# workflow-verification

1. 记录 actor、task_id 和步骤操作键。未知结果按原操作键核验，复用任务而非另建新订单。
2. 从授权试点 Host 调用 `task.status`、`task.events`，UNKNOWN 时调用 `operation.reconcile`。
3. 核对 ERP 订单引用唯一、两套 Host 审计可区分、读取的附件 SHA-256 与提交字节一致。

相关路径见 [组件库](../../COMPONENTS.md) 和 [验收说明](../../CONTRACT.md)。
