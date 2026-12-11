# 0.2 接口

Studio 通过受限 Tauri IPC 调用 Windows 管理进程。Gateway 在 127.0.0.1:8765/mcp 使用 MCP Streamable HTTP。每个 Host 有独立凭据，认证后的 actor 由服务端绑定。默认工具白名单包含健康检查、ACP 能力目录和任务读接口，采购提交及恢复需要另外启用对应权限。

Debian Core 延续 0.1 的 stdio、JSONL、SQLite、签名更新和回滚入口。0.2 采用专用 WSL 实例 AgentOS-Debian-Pilot。采购入口 task.start 接受 workflow=purchase-order-create、instance_id、idempotency_key、input。查询接口 task.status、task.events、task.result、task.wait 使用 task_id。取消只对尚未开始的任务生效。UNKNOWN 通过 operation.reconcile 使用原操作键恢复核验。

ACP 业务步骤复用 P1 运行时和适配器，不直接写 ERP 数据库。测试环境的两个实例固定为 odoo-p1 和 dolibarr-p1。Gateway 审计仅保存 Host、工具、耗时和状态。Studio 管理页面可查看具体任务的脱敏状态和验证字段。
