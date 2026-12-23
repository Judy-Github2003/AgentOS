# Dolibarr 采购盲测与适配器验收

**已实测。** 一个只拿到入口、普通采购账号和合成任务输入的探索执行者，通过中文业务界面保存并批准采购单 **PO2612-0001**。独立验收执行者在冻结后核对了官方 REST API、MariaDB 强制只读事务，以及原附件的 57 个字节。随后，Rust 适配器建成两张新的采购单。冻结单、接口探索试单和适配器回归单分别有独立编号。

## 阶段 A · 普通用户探索

环境是 Fedora WSL 下的 rootless Docker Compose 项目 `agentos-p1-dolibarr`。Web 端口为 `127.0.0.1:18181`，数据库无宿主机端口。数据库、附件、配置和自定义模块各使用一个专有卷，两个镜像均按摘要固定。实例从空库初始化。四个非管理员身份分别用于 UI 盲测、只读、采购录入和批准。第一次登录时，采购入口显示「商务 - 不允许」。管理员在实例侧补齐当前版本启用模块的采购业务权限，探索者从新的普通会话继续操作。账号没有取得管理员身份。详见[环境配置](evidence/dolibarr-isolation.json)与[角色快照](evidence/dolibarr-role-grants.json)。

| 可见界面 | 探索者交付的结果 |
| --- | --- |
| 供应商卡和关联物料 | Juniper P1 Components，供应商代码 P1-SUP-JUNIPER |
| 产品卡和采购选择器 | P1-ALDER-12，Alder Calibration Sleeve，供应商货号 JUN-P1-12 |
| 新采购订单和行表 | 草稿 (PROV1)，数量 3，未税单价 18.75 EUR，保存税率 0% |
| 附件页和批准页 | 文件 juniper-receipt.txt。界面操作「验证和同意」后正式编号 PO2612-0001 |
| 已批准列表、详情和文件下载 | 重新打开后为已批准，未税 56.25 EUR，税额 0，总额 56.25 EUR。批准前后两次下载均匹配原字节 |

冻结清单自身的 SHA-256 为 `cc41191d9b2699fe8b7204cc7035b4ad03aae092efb5376da00628db14f1b054`。清单包含报告、字段映射、时间线和两张业务截图。探索者与验收者是两个独立子 Agent，在同一用户控制的工作站执行。隔离依据是任务身份、凭据分发、操作范围与冻结时间顺序。独立第三方审计和对操作系统读权限的强制沙箱隔离均未实施。[盲测报告](blind/DOLIBARR_BLIND_DISCOVERY.md) · [冻结清单](blind/SHA256SUMS.txt) · [字段映射](blind/field-map.json)

## 阶段 B · 交叉核验

**已实测。** 验收程序先重新计算全部冻结文件的 SHA-256，再通过只读用户读取官方 API。数据库查询在 `SET SESSION TRANSACTION READ ONLY` 和 `START TRANSACTION READ ONLY` 下执行，并检查 `@@tx_read_only=1`。订单原生 ID 为 1，原生状态为 2。供应商身份、产品身份、供应商货号，以及数量、单价、税率、未税金额、税额、含税金额六个数值逐项一致。独立 API 下载的附件 SHA-256 为 `4644138a2cf8f8973e4a48d6043bdfa01abbc8c1fe978603bd587c7e3017329c`。[机器回执](evidence/dolibarr-independent.json) · [核验程序](../../../lab/p1-dolibarr/verify_frozen.py)

**已实测。** 冻结后的接口试单 PO2612-0002 确认了一个差异。UI 把「验证和同意」合成一个可见操作，而 REST 端实际需先调用 validate，再调用 approve，服务端状态依次为 0、1、2。适配器的 confirm 按此顺序执行，并逐次检查最终状态与操作回执。采购单头和行通过同一次原生 POST 提交。写入使用采购组的独立业务密钥，SQL 仅用于独立核验。

## 生成工件、能力及边界

`verified-profile.json` 把冻结页面步骤、经核对的实体字段、角色和发现后的官方接口实现配对。生成器检查冻结 SHA、字段映射 SHA、独立验收结果以及精确版本。一次执行生成 Rust 工具路由和字段表、MCP 工具描述、Python 业务方法、权限与异常目录、版本限制，以及调用共享 Rust 网关的只读回归程序。原生 REST 传输、写入顺序及错误恢复由开发者实现。该案例验证了由已审核业务模型生成接口的路径。面对另一套系统时，原生操作映射和业务断言仍需独立核验。[生成器](../../../adapters/dolibarr-p1/generate.py) · [声明式模型](../../../adapters/dolibarr-p1/verified-profile.json) · [生成校验回执](evidence/dolibarr-codegen.json)

| 业务能力 | Dolibarr 24.0.4 | Odoo P1 对照 |
| --- | --- | --- |
| 查供应商和产品 | 按名称或标识查询，复读供应商身份、可采购商品 | 两套均暴露读接口 |
| 创建供应商及产品 | 未进入本次盲测，不向客户端发布 | Odoo 适配器已单独验证和发布 |
| 建草稿、核金额 | 可在一个原生事务写入多行，本夹具仅验证 0% 税率。标准化行按原生行创建 ID 排列 | Odoo 夹具验证 15% 税率 |
| 确认 | approver 执行 validate、approve。最终状态 approved | Odoo 使用自身采购单确认操作和状态 |
| 附件 | 按 order_id 与 name 寻址；下载后逐字节比对 | Odoo 使用附件整数 ID |
| 发货、收货、记账、删除订单 | 未生成这些工具 | 本案例范围截至批准与附件核验 |

## 生成适配器回归

**已实测。** 最终回归覆盖 13 个公开业务工具和内部只读 operation.lookup。PO2612-0013 为单行，数量 3、金额 56.25 EUR。PO2612-0014 有两行，数量分别为 4 和 2，总额 112.50 EUR。在每组中，三个并发的同键草稿请求各取得相同订单 ID，原生 API 按唯一业务标记各检出一张订单。SQL 对每行数量、单价、税率、产品、供应商、状态及订单金额重新核验。两张订单的附件均经独立 REST 下载并比对。另对一张新单连续严格读取 100 次，100 次通过。[逐工具及采购回执](evidence/dolibarr-regression.json)

**已实测。** 一张单独的负例采购单先写入准备标记，再由独立 ERP 操作者完成批准并上传完全相同的文件内容。两次操作查回均未归属给丢失应答的请求。批准和附件的完成标记只在本次 ERP 写入获确认且字段或字节已读回后保存。应答和完成标记之间中断时，网关可继续只读核对，对没有充分凭证的写入保留 UNKNOWN。权限、错误总额、错误文件内容、同一键不同明细以及跨实例请求另有负例。[独立回归用例](../../../tests/p1_dolibarr.py)

**适用范围。** 数据库表与附件读回可用于独立验收。运行时使用固定回环地址、无代理的官方 REST 业务端点，并检查应用页完整版本号和 API 主版本。生成的兼容范围固定为 Dolibarr 24.0.4 和当前依赖锁。变更版本需重新登记和回归。标准输出中，ERP 没有提供的创建或更新时间标记为 unavailable。实例是单机实验，源端操作标记使用采购单内部备注，适配器写入由当前主机文件锁串行化。多主机、外部操作者并发改写同一备注、非零税、折扣、跨币种及生产部署均待验证，production_approved 为 false。

**已实测。** 共享 Rust 网关对 PO2612-0019 的附件上传与订单批准分别做了成功应答丢失测试。每项逻辑写入执行一次，同键重放返回 UNKNOWN。关闭原网关进程后，新进程仅通过一次只读 operation.lookup 将每项状态恢复为 CONFIRMED。独立官方 API 重新下载了附件，只读 SQL 核实订单已批准。验收程序检查所有 SQLite 表的逻辑转储，以及数据库、WAL、SHM 的原始字节，均未找到合成附件正文和 Base64。附件操作参数仅保存订单 ID、文件名和 SHA-256。[丢应答集成回执](evidence/dolibarr-loss.json) · [集成用例](../../../tests/p1_dolibarr_loss.py)

## 复现与停止

从仓库根目录执行；需要当前用户的 rootless Docker 环境、实验镜像及 Cargo 锁定依赖。部署程序创建账号和测试夹具，启动脚本为同一项目保留独立卷。重复运行原盲测核验需要保留 PO2612-0001 的历史测试库与附件；普通生成适配器回归会另建自己的订单。

```bash
source "$HOME/.local/share/agentos-discovery-lab/lab-env.sh"
bash lab/p1-dolibarr/control.sh setup
bash lab/p1-dolibarr/seed.sh
python3 adapters/dolibarr-p1/generate.py --check
export CARGO_TARGET_DIR="$HOME/.local/share/agentos-discovery-lab/p1-dolibarr/build"
cargo build --locked --offline --manifest-path adapters/dolibarr-p1/Cargo.toml
AGENTOS_P1_ENROLLMENT=1 python3 tests/p1_dolibarr.py
python3 lab/p1-dolibarr/verify_frozen.py
```

生成的 Python 读取回归沿用共享网关的 `AGENTOS_P1_RUNTIME`、`AGENTOS_P1_STATE`、`AGENTOS_P1_ADAPTER`、`AGENTOS_P1_INSTANCE=dolibarr-p1` 与 `AGENTOS_P1_ROLE=reader` 配置。运行 `PYTHONPATH=sdk/python python3 adapters/dolibarr-p1/generated/test_profile.py`。历史回执会在相应验收程序重跑时更新，冻结文件保持原始字节。

停止与恢复使用 `bash lab/p1-dolibarr/control.sh stop` 和 `bash lab/p1-dolibarr/control.sh start`。它们只操作本测试项目，保留数据和权限，便于之后复核。
