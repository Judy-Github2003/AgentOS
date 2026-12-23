# Odoo Community 19 实验系统说明书

> 后续确认 ID 6 的供应商等级为 0。ID 7 经 Purchase → Vendors 登记，供应商等级为 1。两张单据从询价变为已确认采购，商品行、价税和附件均通过官方 API 与 SQL 复核。[供应商与采购流程](../P0_PROCUREMENT_FOLLOWUP.md)

**一个已验证的业务闭环是创建合成联系人、修改城市、重跑去重并从新会话读回。** 在 `agentos_lab` 中，独立只读查询按完整名称 `AgentOS P0 Vendor 20261211` 得到唯一活动记录，ID 6，城市 `P0 Harbor`。该样本的供应商会计或采购身份尚未确定。[独立核验](../P0_DISCOVERY_ACCURACY.md)

## 部署、技术与观测范围

| 对象 | 结论与证据 |
| --- | --- |
| 产品和版本 | Docker 官方 Odoo 19.0、PostgreSQL 16-bookworm 镜像均按摘要固定。运行中 Odoo Debian 包为 `19.0.20261203`，实际数据库服务器为 `16.16 (Debian 16.16-1.pgdg12+1)`。[运行时版本与镜像 ID](../evidence/odoo-independent.json) |
| 进程 | Fedora 45 WSL2 内独立 rootless Engine 管理两个容器，采样时 Odoo 在 Fedora 中的 PID 为 6226、PostgreSQL 为 6061。完整容器 ID、cgroup、启动标记和实效限额可交叉复核。PID 可能随重启改变。[运行快照](../evidence/lab-containers.json) |
| 前端 | 厂商文档描述为 HTML、CSS、JavaScript 单页 Web 客户端，逐步采用 Owl，旧组件机制仍可并存。黑盒看到了语义控件、SPA 操作及请求，单个联系人控件由哪种组件实现尚无运行时证明。[Odoo 19 前端框架](https://www.odoo.com/documentation/19.0/developer/reference/frontend/framework_overview.html) · [浏览器记录](../P0_SYSTEM_DISCOVERY.md) |
| 后端 | 厂商说明业务层使用 Python，数据层使用 PostgreSQL。本实例的 Odoo 包、PostgreSQL 版本与指定合成行已经独立核验。没有推断每次 UI 点击对应的 Python 函数。[Odoo 19 架构](https://www.odoo.com/documentation/19.0/developer/tutorials/server_framework_101/01_architecture.html) · [独立回执](../evidence/odoo-independent.json) |
| 网络和文件 | Odoo 对宿主仅开放环回 18069，PostgreSQL 仅在项目内部网络。容器清单记录三个具名卷和仅供实验的只读挂载。浏览器冻结记录中有联系人搜索、读、保存请求及后台请求。挂载点证明可访问的存储位置，当前证据无法将特定文件的读写归因于某次保存。[容器与挂载](../P0_ERP_LAB.md) · [业务时间线](../P0_BEHAVIOR_TIMELINE.md) |

## 界面、动作与复用

| 场景 | 已验证行为与适用条件 |
| --- | --- |
| 桌面浏览器 | 登录后进入联系人页 `/odoo/contacts`，使用搜索框和 `Search Name` 选项定位完整名称。初查零条，使用 `New`、名称字段和 `Save manually` 创建联系人，另存城市。重跑时找到一条并跳过写入，新上下文重新认证并读回名称和城市。[第一轮发现](../P0_SYSTEM_DISCOVERY.md) |
| H5 触摸视口 | 390 CSS 像素的全新触摸上下文中，桌面搜索入口首次超时。先点击窄屏搜索图标，再使用搜索框、名称筛选和卡片点击后成功读回。覆盖范围限该模拟视口和同一 Odoo 页面。[第一轮发现](../P0_SYSTEM_DISCOVERY.md) |
| 实验自动化覆盖 | 按选定的桌面流程拆为登录、按名查询、新建、改城市、新会话读回五项，浏览器记录覆盖 **5/5**。这是一个业务键的一次流程及其重试。移动适配后读回 **1/1**，原桌面定位器的移动尝试 **0/1**。商品、采购单、状态、附件及真实手机未执行。上述分母不代表整个 Odoo 的功能覆盖率。[行为时间线](../P0_BEHAVIOR_TIMELINE.md) · [准确度口径](../P0_DISCOVERY_ACCURACY.md) |
| 候选接口 | UI 网络元数据观察到 `res.partner` 的 `web_search_read`、`web_read` 和 `web_save`。这支持继续验证具名的联系人查询/读回工作流。对外接口候选另有 Odoo 19 发布的 JSON-2，客户实例提供哪些模型、方法、角色及商业计划条件需独立核对。本轮未发起 JSON-2 调用。第二轮另外通过 Odoo 19 正式发布的外部 JSON-RPC 在本机认证并按名称执行只读 search_read，30/30 次验证了 ID、名称、城市。该接口已列入上游弃用计划；迁移到 JSON-2 需新的凭据与实测。[读回证据](../evidence/official-api-read.json) · [Odoo 19 外部 RPC](https://www.odoo.com/documentation/19.0/developer/reference/external_rpc_api.html)。[业务时间线](../P0_BEHAVIOR_TIMELINE.md) · [Odoo 19 外部 API](https://www.odoo.com/documentation/19.0/developer/reference/external_api.html) |

复用时以目标数据库、合成测试账户、完整业务键、前态和预期字段定义输入。本次重试已验证“已存在时跳过”这一路径。并发重复提交、权限不足时的行为、字段冲突、不同角色的可见性以及正式 API 的幂等语义仍无本次实测证据。[冻结记录与核验](../P0_DISCOVERY_ACCURACY.md)

服务仅限本机环回。实验账号具备联系人 UI 操作权限，第二轮数据库账户仅用于隔离实验核验，SQL 事务强制只读。容器套接字属于专用引擎，ERP 应用不持有该套接字。业务层判断无需读取登录凭据、请求正文或其他业务行。[实验环境及权限](../P0_ERP_LAB.md) · [只读事务](../evidence/odoo-independent.json)
