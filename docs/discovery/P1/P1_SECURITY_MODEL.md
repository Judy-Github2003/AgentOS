# 实验权限与数据边界

[已实测] P1 只使用本机 Fedora 专用 rootless Docker 引擎的两个新 Compose 项目。Odoo 用独立库 `agentos_p1`，Dolibarr 用独立库 `dolip1`。Web 端口绑定 loopback，数据库仅在项目网络开放。容器使用固定镜像摘要并限制内存、CPU 和进程数。[Odoo Compose](../../../adapters/odoo-p1/lab/compose.yaml) · [Dolibarr Compose](../../../lab/p1-dolibarr/compose.yaml)

| 身份 | 授权范围与执行边界 |
| --- | --- |
| 管理员 | 准备独立实例、模块、合成数据和普通账号。凭据保留在 Fedora 实验账号的私有目录 |
| reader | 查询供应商、商品、订单、附件与可读事件。Odoo ERP 自身拒绝 reader 创建供应商 |
| buyer | 在测试库执行获准的建档、草稿与附件操作。Runtime 拒绝 buyer 审批 |
| approver | 在专用测试库内核验并确认采购单，按既有状态和操作完成标记核对归属 |
| 黑盒探索者 | 获给普通 UI 账号、业务任务、URL 及测试工具。初始权限不足的修正和后续可执行动作记录在冻结材料中 |
| 独立核验者 | 冻结后访问正式产品接口及只读 SQL，在同一业务 ID 上逐字段比对，必要时对比原始附件字节 |

角色绑定来自受信进程启动配置，业务消息不能提升角色。两个应用的原生 ACL 粒度不同，Runtime 的角色约束与应用权限叠加。当前 Fedora 账号是实验管理员，同一 OS 用户能读取私有部署文件及重启进程。面向互不信任的员工部署时仍需独立服务身份、凭据托管和业务授权。[原生 ACL 证据](evidence/dolibarr-role-grants.json) · [Odoo 权限测试](evidence/odoo-acceptance.json)

## 审计与采集

业务阶段事件按操作 ID 持久化，拒绝的写请求单独记录角色、工具、已声明操作 ID 和错误码。SQLite 文件位于实验账号私有目录。写入附件后账本保留 SHA-256 以便查回。附件字节通过有权限的 `attachment.get` 按需获取。Dolibarr 断线实验检查了 SQLite 表、数据库、WAL 及 SHM，均未找到测试附件正文或 Base64。观察器存事件元数据，诊断夹具限定在已创建的自有进程。可分享的证据保留合成业务字段、时间、进程身份和回执。盲测截图仅记录批准页和附件页。[附件恢复与隐私回执](evidence/dolibarr-loss.json)

[已实测] 对另一角色的账本及时间线查询会返回 `not_found`。没有有效发布回执、部署指纹出现变化，以及未登记的写能力都会阻断新写。测试引导开关仅用于全新、无注册表的私有回归目录，正常启动器显式清除该开关。两个实例的 `production_approved` 为 false。[Odoo 发布门控](evidence/release-gate-odoo-p1.json) · [Dolibarr 发布门控](evidence/release-gate-dolibarr-p1.json) · [时间线隔离](evidence/timeline-integration.json)

[待验证] 多机并发、第三方绕过 Runtime 直接修改 ERP、可信时间戳、防篡改审计、正式审批链以及 ERP 厂商升级后的兼容性。支付、删除及真实采购均未授权给这个实验服务。
