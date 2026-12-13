# Kanboard 本地合成实验的交叉核验和 ACP 草案

[报告](report.json) 对应 13 条有唯一请求号的记录、2 个业务操作号和 2 项任务。DuckDB 2.0.1 直接读取业务日志、Browser Bridge 与 Playwright 的页面读回，以及 MCP Inspector 读取 Rust 适配器的结果。核验全程只读。

| 业务操作号 | 核验请求 | 任务 ID 和标题 | 关键检查 |
| --- | --- | --- | --- |
| kb-028-01 | kb-028-req-10 | 1 · Synthetic ticket 028 | req-6 首次成功，req-7 重复请求仍对应原任务，数据库计数维持一行。req-9 同号不同内容返回 CONFLICT |
| kb-028-02 | kb-028-req-13 | 2 · Synthetic recovery 028 | req-12 在实验模式主动丢弃回执，保留 UNKNOWN 和 retry=false。同一操作号的后续日志仅有一次查询，未出现再次写入 |

页面只给出任务 ID 和标题。业务日志中的 operationId、任务 reference 和 Inspector 输入及回执必须相同，随后按 ID 与准确标题分别连接 Bridge 卡片和 Playwright 链接。页面读回与 Inspector 各有自己的采集编号，无法从页面独立取到操作号。两次 API 读回使用同一个适配器。这里重新计算的是既有回执的匹配关系，不能证明日志之外没有写入，也没有重新创建任务。

[DuckDB 记录](freeze/duckdb.json) 保留原始分组和九个反例。SQL 只在内存中交换操作号、改变任务 ID、改变标题、删除页面链接、复制卡片、丢弃查回、追加不确定后的写入、改变重复请求对应的任务或复制请求。每个反例都被核验逻辑拒绝。所有反例都是离线扰动，未向系统发出额外的写请求。

## 复验

在 Windows 本目录用 Node.js 24 执行。默认工具目录是 %LOCALAPPDATA%\AgentOS-Discovery-Lab\integration-028。通过 AGENTOS_DUCKDB 可指定同一版本和哈希的 DuckDB CLI。

- 运行 `node check.mjs --replay` 只使用本目录的冻结文件和 DuckDB。会重算九个反例并核对清单和契约。不会启动适配器和生成器。
- 运行 `node check.mjs` 使用原先的三份现场回执和现有 CLI。另起一个本地 Rust 进程，只请求 tools/list，核对 Inspector 记录的二进制哈希和四项工具的实际参数定义。同时调用原版 ACP Generator 执行 acp.discovery.validate。默认查找下载目录的 AgentOS-MCP-Console-0.2.7，可以通过 AGENTOS_ACP_GENERATOR 指定同一哈希的程序。
- `--freeze` 仅供首次生成并保留原始档案。它要求目标目录和文件不存在，不覆盖既有证据。生成时实际执行 discovery.validate、discovery.import 和 draft.generate。

## ACP 的状态和适用范围

[acp.json](acp.json) 沿用旧版注册表字段，enabled 为 false。它只存放在本目录，没有写入现有注册表和网关。[系统规格](kanboard.system.json) 与 [冻结清单](freeze/SHA256SUMS.txt) 是生成器输入。[草案](draft/manifest.yaml) 为 DRAFT、PENDING，**未签名、未激活**。生成器自带骨架只作为草案的一部分，实测适配器源码在 [adapters/kanboard-028](../../../adapters/kanboard-028)。未验证跨版本迁移、生产权限或并发写入。
