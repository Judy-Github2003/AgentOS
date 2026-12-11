# P1 执行记录与复现

实验日期为 2026-12-11。本次研发、构建、采购操作和提交均在本机。P0 工作树位于 `codex/discovery-lab-p0`，冻结提交为 `6524e4638470c876a6dbc90f34cfc61f9ae5374e`。P1 从该提交建立独立 Git 工作树和 `codex/discovery-lab-p1` 分支。P0 的 123 个基线文件按 Git 原始 blob 计算 SHA-256。[冻结清单](P0_EVIDENCE_MANIFEST.md)

## 实际执行顺序

1. 检查 Windows、Fedora WSL、可用磁盘和 Docker。Fedora WSL 可见约 15.5 GiB 内存，初查可用约 12.8 GiB，Linux 文件系统约 937 GiB 可用。Docker Desktop 当时离线，实验复用 Fedora 上的专用 rootless Docker 引擎。保留了原有 P0 Odoo 及其他项目。
2. 为 Odoo 和 Dolibarr 建立独立 Compose 项目、数据库、普通角色、合成数据与附件。对已启动的服务检查 loopback 端口、镜像摘要和资源限额。
3. 独立探索者用普通 UI 完成 Dolibarr 采购闭环后先冻结文件，再由另一执行者使用官方 API 和只读 SQL 校准业务字段。[冻结原件](blind/DOLIBARR_BLIND_DISCOVERY.md) · [独立回执](evidence/dolibarr-independent.json)
4. 编译共享 Runtime 和两个 Rust 适配器，通过真实 SDK 和 MCP 执行采购、核验、重复请求、角色不符、账本重开及应答丢失等用例。修正了首个附件的空目录响应、同一单被其他操作批准、异常子进程返回伪成功及同键异操作 ID 的处理。[网关完整性](evidence/runtime-integrity.json) · [真实附件及批准丢应答](evidence/dolibarr-loss.json)
5. 执行单变量字段实验、四路线独立读取、30 次独立写入、100 个故障回放和两批共 200 条跨层操作关联。单独停启 Odoo 和其专用数据库，验证原单及操作状态仍在。[性能报告](P1_PERFORMANCE.md) · [停启回执](evidence/odoo-restart.json)
6. 绑定部署版本、业务字段结构、构建产物、回归与 SQLite 账本身份，拒绝不匹配的新写。检查 P0 旧入口、冻结哈希、Git 暂存材料与测试秘密。[兼容性](P1_COMPATIBILITY.md)

## 在本实验机重跑

从 P1 工作树根目录，在 Fedora 实验账号的 Bash 中运行。需能访问已配置的私有 rootless Docker、Rust stable GNU 工具链、系统 SQLite 和依赖缓存，系统 Python 有 MCP SDK，浏览器 venv 有 Playwright 与已安装的 Chromium。离线重建依赖 P0 私有工具包，其他电脑需按环境重新配置工具路径。

```bash
export AGENTOS_P1_BROWSER=/home/agentos/agentos-p0-browser.XsMhit
export PLAYWRIGHT_BROWSERS_PATH="$AGENTOS_P1_BROWSER/browser"
export AGENTOS_P1_STATE="$HOME/.local/share/agentos-discovery-lab/p1-state"
bash scripts/p1-lab.sh setup
bash scripts/p1-qualify.sh
bash scripts/p1-launch.sh dolibarr-p1 reader --jsonl <<'JSON'
{"tool":"erp.capabilities"}
JSON
```

首次实例准备由 Odoo 的 accounts.py 和 Dolibarr 的 seed.php 建立合成账号与采购主数据。资格验证会另建带唯一操作键的真实合成订单、附件和临时私有账本，并更新资格回执。Dolibarr 优先以冻结单采样字段，原单缺失时，可从本轮已核验的采购单和附件采样。该回退在另一张真实已批准单上实测，最后版本未再次从空卷完整重装。复演历史盲测需由新探索者在另一套独立实例进行。[新样本回退](evidence/business-shape-fallback.json)

| 复核目的 | 入口 |
| --- | --- |
| Odoo 权限、并发、应答丢失、逐字节及只读 SQL | [Odoo 适配器报告](P1_ODOO_ADAPTER.md) |
| Dolibarr 盲测、生成物一致性与重复回归 | [Dolibarr 报告](P1_DOLIBARR_BLIND_TEST.md) |
| 四路线读取、30 笔独立写入及资源 | [性能报告](P1_PERFORMANCE.md) |
| 发布门控、字段结构和账本恢复 | [资格脚本](../../../scripts/p1-qualify.sh) · [发布回归](../../../tests/p1_release.py) |
| 固定自有夹具的诊断与离线回放 | [事件关联与复算命令](P1_EVENT_CORRELATION.md) |
| 停止、保留数据卷、恢复 | `bash scripts/p1-lab.sh stop`、`bash scripts/p1-lab.sh start`。四个 P1 容器均已实测停启。[回执](evidence/deployment-rollback.json) |

离线核验使用 `python3 tests/p1_verify_delivery.py`。该脚本检查文档引用、盲测原件、发布回执哈希、业务字段计数以及事件样本，运行时不连接 ERP。

对 Odoo 四路线基准，先以买方会话运行 `python3 benchmarks/p1_seed.py` 解析或生成合成供应商，将输出设为 `AGENTOS_P1_BENCHMARK_ID`，再以 reader 运行 `python3 benchmarks/p1_routes.py --rounds 25 --out <输出路径>`。本地 SDK 需要与启动器相同的 `AGENTOS_P1_RUNTIME`、`AGENTOS_P1_ADAPTER`、`AGENTOS_P1_ROLE`、`AGENTOS_P1_INSTANCE` 和 `AGENTOS_P1_STATE`。

本次保留两个 P1 测试服务及私有测试数据，便于按记录 ID 复核。暂停脚本只针对两个 P1 项目。Git 提交见 `git log --oneline 6524e46..codex/discovery-lab-p1`。
