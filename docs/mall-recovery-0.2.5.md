# Mall ACP 0.2.5 不确定订单恢复

## 如何判断

先使用原 Host 和原幂等键调用 `mall.operation.get`。对于 `UNKNOWN`，调用 `mall.operation.reconcile`。对账查询已认证 H5 会员唯一订单、商城后台同一订单及官方 SKU 库存接口，核对商品、SKU、数量、金额、会员、地址、付款、物流和库存。对账阶段的 Mall 请求仅做登录和业务只读查询。

| 核对结果 | 处理 |
| --- | --- |
| 找不到足够的副作用证据，或两个视图对不上 | 保持 `UNKNOWN`，保留原键和证据，由业务负责人检查。 |
| 匹配的待付款订单，原库存 50，锁库存 2，且没有付款、发货或收货 | `NEEDS_MANUAL_ACTION`，返回已核对的订单号、SKU、库存和操作步骤。原键重放仍返回同一记录。 |
| 已付款或已发货，最终验收字段尚未齐全 | 保持待对账。无需创建另一单或重复付款、发货。 |
| 同一订单已关闭，仍有锁库存 | `NEEDS_MANUAL_ACTION`，交商城维护方核对库存，保留关闭状态和锁库存证据。 |
| 同一订单已关闭，原库存保持且锁库存已归零 | 记录关闭与释放的读回，保留 `NEEDS_MANUAL_ACTION`，由业务负责人依据独立只读回执归档。 |
| 同一订单已收货，付款、物流、收货、库存及运行身份验收通过 | 记录 `SUCCEEDED`。 |

每个持久化事件带有递增的操作序号。AgentOS 记录自身的 UTC epoch 毫秒，旧账本迁移保留事件顺序并标记缺少原始时间。读回归属分别记录 Mall 应用时钟、MySQL `NOW()` 和 AgentOS 时钟。

## 待付款订单处理

固定 Mall 后台的关闭方法只更新状态并写一条流水，SKU 锁库存不会由该方法释放。H5 的取消路径有事务注解，先查未付款状态，再按主键更新，并对 SKU 锁库存做无下限扣减。付款路径也会按主键更新。AgentOS 的本地 lease 无法为商城侧的并行付款、过期任务和人工取消提供互斥，因此该版本只启用人工处理，不暴露自动取消工具。读回通过网关保持同一 Host 授权，独立 SQL 验收账号仅有 `SELECT`。 [后台关闭实现](https://github.com/macrozheng/mall/blob/dcaa93b3150352e5044708d7211b5bed0af4509f/mall-admin/src/main/java/com/macro/mall/service/impl/OmsOrderServiceImpl.java#L61) · [H5 取消与付款实现](https://github.com/macrozheng/mall/blob/dcaa93b3150352e5044708d7211b5bed0af4509f/mall-portal/src/main/java/com/macro/mall/portal/service/impl/OmsPortalOrderServiceImpl.java#L253) · [库存 SQL](https://github.com/macrozheng/mall/blob/dcaa93b3150352e5044708d7211b5bed0af4509f/mall-portal/src/main/resources/dao/PortalOrderDao.xml#L77)

1. 在 Mall 后台的「订单管理 → 订单列表」按回执订单号查看。核对会员、商品和待付款状态。如果已付款、已发货或数据不一致，保留待处理并交业务负责人核对。
2. 业务负责人确认不存在并行支付、发货或逾期取消任务。无法确认时，交商城维护方处理。
3. 经业务负责人批准后，由原账号在 H5 的「我的订单 → 订单详情」核对同一订单号，操作一次「取消订单」。若应答不明确，先做只读核对并保留回执。
4. 再次核对同一订单状态、支付与发货历史、SKU 实物库存、锁库存和重复订单数。后台「关闭订单」和直接 SQL 写入不用于回收库存。 [H5 页面](https://github.com/macrozheng/mall-app-web/blob/b1eb3cde1d74fbf62e72195bafd9322c8149f4c8/src/pages/order/orderDetail.vue#L101)

## 独立验收与复现

- `pilot/checks/mall-order-recovery-025.mjs --adapter <exe> --out <新证据目录>` 只接入专用 0.2.5 端口。真实 Mall 提交新合成订单后，脚本截留应答，核对了本轮启动的 Adapter 进程和 `creating_order` 检查点，再终止该进程。随后调用实际 MCP 工具取回 `UNKNOWN` 和人工候选，核对原键重放及跨 Host 拒绝。
- `node pilot/checks/mall-verify.mjs --hardening-025 --phase unpaid --run-id <run> --sku <sku> --customer <会员> --order-sn <订单号> --out <新 JSON>` 执行独立只读快照。阶段 `closed` 检查订单关闭且锁库存为零。两阶段都检查没有支付、发货或收货副作用。常规成功订单继续使用 `--phase final`。
- `pilot/checks/mall-journal-disk-025.ps1 -TestExecutable <cargo test --no-run 产物> -OutputFile <新日志>` 在新建 WSL 测试发行版临时挂载 128 KiB、32 inode 的 tmpfs。真实 Windows 日志持久化路径在耗尽 inode 时无法创建临时文件，在块耗尽时保留了 4096/24614 字节的失败写入量，两次均保留原记录 SHA。空间释放后提交成功。同步和改名失败另由测试隔离注入。
- Rust 测试覆盖截断、非法 UTF-8、未知版本、字段缺失、actor/run/key 不一致、伪造事件序号、部分待写文件及遗留锁文件。只有在 OS lease 可得时才判断进程已离开。已有 run 归属而正式记录缺失时，原键不得产生新业务写入。
- 对已损坏或丢失的正式记录，本机 Studio 操作者可使用 `--restore-journal-copy OWNER RUN_ID KEY PATH SHA256`。必须具有私有配置、原 run 归属与独立留存备份摘要。恢复前以内容摘要保存损坏原字节。恢复后的状态统一为 `UNKNOWN`，再通过原 Host 和键做只读对账。现有有效记录或正在运行的 lease 会拒绝替换。

实机终止样本只产生一笔待付款订单。该订单的 23 项独立 SQL 核验通过，原库存 50，锁库存 2。恢复路径完成了识别、隔离和交接，订单继续留在合成测试环境等待业务处理。
