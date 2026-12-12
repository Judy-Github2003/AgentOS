# Mall 只读数据库验收

在 AgentOS worktree 根目录运行。验收器用 Node.js、WSL 和专属 Compose 中的 MySQL 客户端。请先完成对应浏览器或 Harness 业务流程，准备该笔合成订单的实际编号，以及测试事先约定的 SKU、会员和物流字段。

```powershell
node pilot/checks/mall-verify.mjs --run-id MALL-CODEX-023-001 --sku AGENTOS-MALL-MALL-CODEX-023-001 --customer synthetic_member_01 --order-sn <订单编号> --delivery-sn AGENTOS-TRACK-MALL-CODEX-023-001 --company <物流公司> --out ./mall-codex-db.json
```

将尖括号内容替换为浏览器或 Harness 实测所得。命令中的 SKU 和会员名是用法示例。至少一个精确的合成业务键必须包含本轮 run ID。输出路径的父目录必须已存在，文件按新建方式写入。

| 参数 | 用途 |
| --- | --- |
| `--run-id`、`--sku`、`--customer` | 选定唯一的合成业务标识 |
| `--order-sn`、`--delivery-sn`、`--company` | Final 阶段的精确订单号和物流预期 |
| `--unit-price`、`--quantity`、`--initial-stock` | 分别默认 19.90 元、2 件、50 件 |
| `--pay-amount`、`--pay-type` | 可核对实付金额和具体支付类型。实付默认单价乘数量，支付类型默认接受数据库定义的已支付类型 |
| `--product-sn`、`--category`、`--address-detail` | 可强化货号、分类名及合成收货地址核对 |
| `--review-status` | 默认 1，即审核通过。若显式传入 0，回执会注明验收预期为未审核 |
| `--phase cart` | 在下单前取证，核验商品、会员、收货地址和购物车。此阶段省略订单号与物流参数 |
| `--cart-receipt` | Final 阶段可加载同一容器、同一 run 的下单前回执，与最终商品、客户、订单交叉核对 |

验收器根据项目与服务标签定位 `AgentOS-Mall-Lab` 内的 MySQL 实例。它读取 `CURRENT_USER()`、当前 schema 和 `SHOW GRANTS`，确认凭据仅有 `mall.*` 的 SELECT 权限，再在同一个只读事务中读取相关行。

Final 回执包含唯一商品及 SKU、上架和审核状态、扣减后库存和锁库存、客户、订单、订单行、配送单号、已收货状态与时间、发货历史和购物车回读。收货人电话只用于数据库中的精确匹配。回执不包含电话、明文凭据、支付令牌或会员密码。数据检查不满足预期时，仍写入 JSON 并返回非零退出码。身份或权限不匹配时，业务查询立即中止。

若业务系统没有保留某个状态的操作历史行，回执列出缺失的状态，并单独核对订单生命周期字段。模拟支付路径的证据来自本地前端配置和请求记录，数据库回执负责核对已支付状态、类型、金额与时间。
## Mall 0.2.4 可靠性档案

使用 `--reliability-024` 令同一核验器读取 `AgentOS-Mall-Reliability-024` 的 `agentos-mall-reliability-024` 专用 MySQL。该选项检查合成客户的所有订单数量、该订单唯一发货事件和 SQL 会话时区。结果保留原始订单时间以及 `timestamp_policy`。应用发货事件参与业务时间顺序检查。由 SQL `NOW()` 写入的运单时间与该事件只允许相差一个存储刻度，即一秒。适配器的阶段序列另外验证同秒业务操作的执行顺序。省略该选项会继续使用 0.2.3 的原有核验档案。 [可靠性验收](mall-campaign.md)
