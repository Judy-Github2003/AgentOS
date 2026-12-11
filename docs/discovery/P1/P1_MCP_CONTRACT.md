# MCP Gateway

[已实测] 这是 Rust rmcp stdio 服务。受信启动器以实例和角色启动一个服务进程。MCP 会话进行 `initialize`、`tools/list`、`tools/call`。`tools/list` 从适配器能力清单生成可见业务工具。采购确认在工具列表中可见，执行时再校验部署角色。Dolibarr 工具输入采用随冻结映射生成的 JSON Schema。[网关源码](../../../runtime/src/main.rs) · [Dolibarr MCP 描述](../../../adapters/dolibarr-p1/generated/mcp-tools.json)

在已完成安装和资格验证的 Fedora 环境中，将 MCP 客户端的 command 设为 `bash`，args 设为工作树的绝对路径 `scripts/p1-launch.sh`、`odoo-p1`、`reader`。将已安装的 Playwright 实验目录通过 `AGENTOS_P1_BROWSER` 提供给启动器。切换 Dolibarr 时使用 `dolibarr-p1`。启动器重新采集部署画像，协议消息通过 stdout，启动信息进入 stderr。

```json
{"name":"purchase_order.verify","arguments":{"arguments":{"id":1,"expected_state":"approved","expected_total":56.25}}}
```

上例是 Dolibarr 冻结单在 `tools/call` 的 params。外层 `arguments` 属于 MCP，内层 `arguments` 属于业务请求。工具错误设置 MCP `isError` 并返回结构化业务机器码。成功使用 `structuredContent.result`。业务写请求另附 `context`，与 JSONL 相同，客户端提交的角色声明无法改变进程的实际角色。

[已实测] 官方 Python MCP 客户端分别握手、列举、查询和检查未知能力。Odoo 另由 MCP 完成写入、服务进程重开和同键重放。P0 的旧只读工具在原服务上仍读到 ID 6、城市 P0 Harbor。[Odoo MCP 写入](evidence/odoo-mcp.json) · [Dolibarr 集成](evidence/gateway-dolibarr-p1.json) · [旧入口复核](evidence/p0-compatibility.json)
