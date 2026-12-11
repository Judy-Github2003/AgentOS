# Odoo 黑盒发现的独立核验

**冻结时预先写入了两项可从数据库核验的预期，第二轮均吻合。** 本次分母是一个 Odoo 实例、一条合成联系人记录、两个字段级断言。其余黑盒陈述包括 UI 操作顺序、移动布局和网络观察，使用各自的证据单列。[只读查询、输入和结果](evidence/odoo-independent.json) · [黑盒记录](P0_SYSTEM_DISCOVERY.md)

| 冻结预期 | 独立查询 | 对照结果 |
| --- | --- | --- |
| 指定完整名称的活动联系人数量为 1 | 在 `public.res_partner` 中按完整名称精确匹配。共 1 行，其中 `active=true` 的行有 1 行 | 吻合 |
| 该联系人的城市为 `P0 Harbor` | 唯一匹配行的 `city` 为 `P0 Harbor` | 吻合 |

查询另取得数据库内部 ID **6**。冻结文件没有预报 ID，因此 ID 用作今后复核的本实例标识。重复运行和新浏览器上下文也没有增加字段断言的分母。第二轮检查时最终数据具有预期内容，单次数据库快照无法重建此前每一次 UI 写入或确认它的发起人。[机器证据](evidence/odoo-independent.json) · [第一轮操作时间线](P0_BEHAVIOR_TIMELINE.md)

## 两轮如何隔离

2026-12-11 14:32:16（上海时间），第一轮将预期冻结在 Fedora 的 `/home/agentos/agentos-p0-browser.XsMhit/odoo_blackbox_frozen.json`。第二轮开始前重算 SHA-256，结果为 `0f31d9ca1ca6f5a5203d364e2cae5c965d42b5627a7235a5fc0666b50d60b743`。机器记录中的复核事务在 14:33:38 执行。核验先检查私有 Unix 套接字、数据根、rootless 状态及两项 Compose 项目与服务标签，再进入 `agentos_lab`。事务实际返回 `transaction_read_only=on`。[冻结摘要、时间与目标身份](evidence/odoo-independent.json)

查询只返回名称等于 `AgentOS P0 Vendor 20261211` 的行，仅保留 ID、名称、城市、活动状态和聚合数量。另查该表的 `supplier_rank` 列是否存在，结果为否。**当前业务结论是已建立活动联系人。** 名称中的“Vendor”、联系人应用和字段不存在均不足以判定采购、会计中的供应商身份。[SQL 和查询回执](evidence/odoo-independent.json)

## 单列的 UI 发现

| 发现 | 证据支持的范围 |
| --- | --- |
| 初查零条、新建、保存、修改城市，重跑跳过重复创建和写入 | 冻结的第一轮顺序与界面回读支持本次操作轨迹。数据库核对最终状态 |
| 新桌面上下文重新认证后，查到一条并读回名称、城市 | 一个测试账号、一个浏览器版本和一个合成业务键的独立会话回读 |
| 390 像素触摸视口需要先展开搜索 | 原桌面入口超时一次，按窄屏界面调整后新会话读回成功一次。实际手机、原生 WebView 尚待验证 |
| 网络中出现搜索、保存及并行后台请求 | 方法、路径及 HTTP 状态支持请求出现过。第二轮已另验该实验账号的正式 JSON-RPC 只读查询；请求体、其他业务角色权限与服务端函数调用仍需各自验证。[正式 API 回执](evidence/official-api-read.json)。 |

上述证据来自[第一轮记录](P0_SYSTEM_DISCOVERY.md)和[业务时间线](P0_BEHAVIOR_TIMELINE.md)。现有样本不足以估计对陌生 ERP、任意联系人、失败输入或并发写入的总体准确率。
