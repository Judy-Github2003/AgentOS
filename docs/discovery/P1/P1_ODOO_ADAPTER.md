# P1-A · Odoo 采购适配器

2026-12-11 在 Fedora WSL2 的本地 rootless Compose 项目 `agentos-p1-odoo` 完成采购、附件、权限和恢复验收。订单 **P00006** 经普通采购员建立、审批员确认，独立 XML-RPC 客户端读到商品 14、数量 2、单价 12.50、未税 25.00、税额 3.75、含税 28.75。附件 85 字节与输入逐字节一致。原生 ID 6 仅在 `odoo-p1` 的采购单模型内有效。[业务与 SQL 回执](evidence/odoo-acceptance.json)

## 接口与数据范围

| MCP 工具 | 业务行为 | 约束或取证依据 |
|---|---|---|
| erp.capabilities | 现场调用 Odoo 的 common.version，报告能力清单和版本 | 本轮允许 19.0.20261203，包管理器独立读到相同版本 |
| supplier.search / get / verify / create | 查询、登记供应商，核验 P1 引用、原生 ID 及正数 supplier_rank | 精确名称查找最多 50 条并报告截断，支持可选城市 |
| product.search / get / create | 登记和读取可采购商品 | 内部参考号携带稳定操作标记 |
| purchase_order.create_draft / get | 以一次 Odoo 模型调用提交单头和全部行，再读取单头、明细 | 1–25 行，每行明确商品、数量、单价、税率。本实验币种精度 2 位，采购税 15% |
| purchase_order.confirm / verify | 检查草稿，调用原生 button_confirm，读取已采购状态与确认标记；验算行和总金额 | 只有审批角色可经 Runtime 提交确认。确认限本项目且来源字段为空的草稿 |
| attachment.upload / get / verify | 绑定采购单，写入、读回并比较原始字节 | 1–65536 字节，回执保留尺寸及摘要 |
| operation.status / reconcile | 从 Runtime 账本查询状态或发起 ERP 只读核对 | 未确认结局保留 UNKNOWN。不同角色不能查询彼此的账本项 |

Rust 适配器运行 `agentos.p1.v1`，和 P0 独立构建。对外调用由共享 Runtime 承担。记录保留原生 ID、带实例与实体的 URN、ERP 名称和版本、原生时间、字段和验证状态。行项目也保留独立 ID。独立 PostgreSQL 查询仅用于验收。业务写入全部使用 Odoo 官方 RPC。Odoo 已公布外部 RPC 的后续迁移路径，版本门限按当前实测发布包管理。[官方 RPC 文档](https://www.odoo.com/documentation/19.0/developer/reference/external_rpc_api.html) · [JSON-2 文档](https://www.odoo.com/documentation/19.0/developer/reference/external_api.html)

## 状态恢复

一次写入由租户、实例、operation_id、idempotency_key、expected_state 和部署绑定角色共同约束。所有同实例调用者须共用持久的 Runtime 状态目录。Rust 后端为供应商、商品、草稿和附件分别在 ref、default_code、partner_ref 和 description 写入作用域标记。恢复时读取对应记录，并与原业务字段核对；附件还要核对所属订单和原始内容摘要。

确认操作另以原生 origin 保存确认引用，并对同一采购单串行执行不同键的审批。若业务已确认而确认引用尚未写成，或确认来自其他操作，只读核对将保留 UNKNOWN。已存在来源文档的采购单不进入这一实验流程。这个保证依赖本地共享账本、单一适配器部署和保留的 ERP 业务引用，适用于当前测试实例。跨部署、外部人员同时修改字段及多币种复杂税务未经认证。

## 实测覆盖

| 场景 | 通过情况 | 独立核对 |
|---|---:|---|
| 常规成功调用 | 28 次，含 10 次恢复查询 | 另有 10 个并行不同键登记商品，实际 ID 各异 |
| 异常或纠错请求 | 24 次 | 越权、角色伪造、无效供应商、非法数量、金额错误、附件不匹配、损坏编码、重复键改参数、重复确认均遭拒 |
| 相同键并行登记 | 10 组 × 4 个独立进程 | 每组 4 个结果 ID 相同，每个业务标记在 PostgreSQL 只有 1 行 |
| 成功后故意丢弃适配器返回 | 10 组 | 5 类写入各 2 组。重启 Runtime 后重放先返回 UNKNOWN，只读核对找到原记录后才转 CONFIRMED |
| 无结果可证 | 2 种 | 提交前断线找不到供应商记录；别的操作已经确认同一订单也不归给断线请求 |
| 不同键同时确认同一草稿 | 2 个请求 | 一个 CONFIRMED，一个 FAILED，确认引用属于成功请求 |
| 新增记录基数 | 35 个不同操作键 | 只读事务核对 13 个供应商、13 个商品、6 张采购单、3 个附件，逐键均为 1 行 |
| 单独一轮常规写入 | 30 个全新键，各提交一次，无重试 | 10 个供应商、10 个商品、10 张草稿。官方 reader API 与只读 SQL 均逐键找到 1 条。含 Runtime 冷启动的写调用 P50 712.122 ms，P95 1058.434 ms |
| 原生角色权限 | 3 项 | reader 对采购单无写权限、对联系人无创建权限、实际调用创建被 ERP 拒绝 |
| MCP 入口 | 2 个独立 stdio 会话 | 第一个创建商品 27，关闭进程后第二个同键重放仍为商品 27，均经 get 和 operation.status 核对 |
| Odoo 与 PostgreSQL 停启 | 2 个容器的启动时间均更新 | 恢复 P00006 的状态、28.75 的含税金额、原确认引用，原草稿操作的账本状态仍为 CONFIRMED |

[JSONL 业务与恢复回执](evidence/odoo-acceptance.json) · [额外 30 次独立写入](evidence/odoo-independent-writes.json) · [标准 MCP 客户端回执](evidence/odoo-mcp.json) · [容器停启对照](evidence/odoo-restart.json) · [实例及镜像指纹](evidence/inventory-odoo.json)

## 部署、复验与停启

在该实验室 Fedora 的普通用户终端、P1 工作树根目录执行。使用专用 rootless Docker socket。Compose 固定 Odoo 与 PostgreSQL 镜像摘要，仅发布本机 18189，PostgreSQL 16.16 使用内部网络。初始化脚本在仓库外的私有目录生成账号，普通角色只读取自己的档案。业务授权边界还包括 Runtime 的角色、实体范围和操作前置状态。鉴权信息与附件正文不进入验收回执。

```bash
source ~/.local/share/agentos-discovery-lab/lab-env.sh
bash adapters/odoo-p1/lab/setup.sh
bash scripts/p1-build.sh
(
  export AGENTOS_BUILD_DIR="$HOME/.local/share/agentos-discovery-lab/p1-build/odoo"
  source scripts/p1-build.sh
  cargo build --locked --manifest-path adapters/odoo-p1/Cargo.toml
)
python3 tests/p1_odoo_acceptance.py
python3 tests/p1_odoo_independent_writes.py
python3 tests/p1_odoo_mcp.py
```

测试脚本自建私有状态目录和带唯一标识的合成数据。跨进程重复请求通过同一个目录共享账本。回执在终端打印的目录中。持续回归使用单独的引导环境，默认运行实例须由版本注册门放行。按标准 MCP 协议启动 Runtime 时使用 `AGENTOS_P1_INSTANCE=odoo-p1` 和部署选定的 `AGENTOS_P1_ROLE`、`AGENTOS_P1_ADAPTER`、`AGENTOS_P1_STATE`。凭据文件保存在 Fedora 私有目录 `~/.local/share/agentos-discovery-lab/p1-odoo/private`。

暂停及恢复使用下列两条命令，命名卷保留。停启前须确认同一实验实例没有进行中的计时或写入。服务停启对照脚本还会核对容器启动时间、既有采购单和原账本状态。

```bash
bash adapters/odoo-p1/lab/stop.sh
bash adapters/odoo-p1/lab/setup.sh
python3 tests/p1_odoo_restart.py --restart /absolute/path/to/odoo-acceptance-RUN
```

[实现与固定依赖](../../../adapters/odoo-p1/) · [数据生成与业务验收](../../../tests/p1_odoo_acceptance.py) · [独立故障注入](../../../tests/p1_odoo_reply_loss.py) · [真实 MCP 客户端](../../../tests/p1_odoo_mcp.py) · [停启回归](../../../tests/p1_odoo_restart.py)
