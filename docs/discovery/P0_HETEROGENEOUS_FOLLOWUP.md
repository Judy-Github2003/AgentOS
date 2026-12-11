# 异构 ERP 业务读取复验

另一个独立的 React 样本为 InvenTree 1.7.5，库存料号 AGOS-REACT-001 已经在桌面、平板模拟、业务 API 和只读数据库中核验。该产品明确提示手机视口使用原生应用。[React 实测](P0_REACT_FOLLOWUP.md)

2026-12-11 在本机 Fedora WSL 的专属 rootless Docker 中复验。四套上游 ERP 各自使用独立 Compose 项目。浏览器使用已有的沙箱 Chromium 和 Playwright，每次复读重新登录，只允许该样本的回环端口。Dolibarr 客户和 GoEasyERP 科目由正常产品界面生成。ERPNext 物料清单经登录后的正式 API 建档。Apache OFBiz 使用上游随版本发布的样例客户。

| 上游样本 | 浏览器实际操作和可见结果 | 独立核对 |
| --- | --- | --- |
| Dolibarr 24.0.4，PHP 8.5.13 | 在第三方档案创建合成客户。重新登录后客户卡片显示 `CU2612-00001`、`AgentOS Lab Customer`。卡片的浏览器上下文报告 jQuery 3.6.4。 | 用本项目 PostgreSQL 按完整合成名称查询 `llx_societe`，客户编码、名称均吻合。 |
| Apache OFBiz 24.09.09，Temurin 17.0.21+9 | 登录 Party Manager，客户 Profile 的 Party ID 为 `DemoCustomer`，Name 为 `Demo Customer`。 | 读取同一发行镜像随附的 `OrderDemoData.xml`，命中相同 Party ID 和名字。这一核对能确认该样例的预期值。 |
| GoEasyERP v0.1.219，Go、SvelteKit | 为 `AgentOSGoLab` 创建总账科目。重新登录后 Chart of Accounts 列表显示 `91001`、`AgentOS lab clearing`。浏览器也加载了 SvelteKit 构建资源。 | 在本项目 PostgreSQL 的 `AgentOSGoLab$G_L_Account` 中按主键读取，科目编码和名称均吻合。 |
| ERPNext 16.63.0、Frappe 16.65.0，Vue 业务组件 | 在 Manufacturing 的 BOM Browser 打开 `BOM-P0-BOM-ASSY-001`，读取组件物料 `P0-BOM-PART`。浏览器加载对应 BOM Vue 模块，观察到一个 Vue 挂载点；组件自己的 BOM 树读取 HTTP 200。 | 另一登录会话请求正式 BOM 文档资源。BOM 编号、组件料号吻合，文档还返回数量 4。 |

按四个业务记录计，四次独立读取均吻合。业务键在建档时已知，这项实验衡量复读的一致性。它没有测量未知数据上的发现召回率、误报率或针对整套 ERP 的覆盖率。浏览器实测和独立读的时间及冻结文件 SHA-256 均在证据中。[浏览器读数](evidence/hetero-ui-frozen.json) · [独立读数](evidence/hetero-independent.json) · [启动前 Compose 审查](evidence/hetero-compose-review.json)

GoEasyERP 的业务页实际调用 `GET /api/tables/G_L_Account/list` 并返回 200，响应内的编码、名称与 UI 和数据库核对一致。发布镜像包含 Go 模块声明，前端锁文件记录了 Svelte 5.60.1 与 SvelteKit 3.4.1。[业务接口证据](evidence/hetero-go-api.json) · [发行镜像的技术栈证据](evidence/hetero-stack.json)

ERPNext 的技术栈结论限于所测 BOM Browser。上游精确版本的入口函数载入 `BomBrowser.vue` 并调用 `mountVueIsland`，现场浏览器也加载 `erpnext.bom_browser.island.CwVXKTB8.js`。正式接口校对位于新会话。

[Vue 浏览器记录](evidence/hetero-erpnext-vue-frozen.json) · [正式业务接口校对](evidence/hetero-erpnext-independent.json) · [模块入口源代码](https://github.com/frappe/erpnext/blob/v16.63.0/islands/src/bom_browser/index.js)

## 运行入口与复验条件

| 项目 | 本机入口 | 初始化要点 |
| --- | --- | --- |
| `agentos-p0-dolibarr` | `http://127.0.0.1:18171` | 本次指定 PostgreSQL。此版本自动初始化脚本仅为非 PostgreSQL 数据库建表。经内置安装向导完成 PostgreSQL 建表、创建管理员并设置 `install.lock`；在 Setup 保存公司和国家，启用第三方模块。客户编码按产品规则自动生成。 |
| `agentos-p0-ofbiz` | `https://localhost:18172/partymgr/control/main` | 使用 `24.09.09-preloaddemo`。该镜像已装载演示账号，初始化环境变量不会覆盖已装载账号。浏览器仅在该项目的 HTTPS 回环来源接受其本地证书。 |
| `agentos-p0-goeasyerp` | `http://127.0.0.1:18173` | 后端、前端、反向代理和 PostgreSQL 各自运行。公司标识 `AgentOSGoLab` 满足上游命名规则。健康端点返回 200 后，通过内置设置页使用私有一次性 token 建立首个合成用户。 |
| `agentos-p0-erpnext` | `http://127.0.0.1:18174` | 上游快速演示拓扑的 11 个服务采用专属内部网络，只有 nginx 另接本项目的入口网络。官方向导创建 `AgentOS BOM Lab`，用正式文档 API 建立两个合成物料和一张 BOM，通过原生制造业务页面复读。[固定镜像清单](../../lab/heterogeneous/erpnext.yaml) · [启动审查](evidence/hetero-erpnext-compose.json) · [上游部署说明](https://github.com/frappe/frappe_docker) |

可复用的固定摘要清单在 [Dolibarr](../../lab/heterogeneous/dolibarr.yaml)、[Apache OFBiz](../../lab/heterogeneous/ofbiz.yaml)、[GoEasyERP](../../lab/heterogeneous/goeasyerp.yaml) 和 [GoEasyERP 反向代理](../../lab/heterogeneous/go-nginx.conf)。清单按产品分开复制到专属运行目录，将相应清单命名为 `compose.yaml`。私有文件位于运行目录的 `private/`，该目录权限为 0700。Dolibarr 使用 `db`、`admin` 两个密码文件。GoEasyERP 使用 `db` 和 `app.env`，其中包含对应的 `DB_PASSWORD`、随机 `JWT_SECRET` 与 `SETUP_TOKEN`。OFBiz 的演示镜像可用空的 `private/app.env`。ERPNext 使用 `private/db`、`private/admin`，分别用于独立 MariaDB 和站点管理员。GoEasyERP 另需将反向代理配置放在运行目录。重复使用已验证的项目时保留其现有凭据和卷。

各项目使用专属网络和带项目前缀的卷。只有入口服务发布到 127.0.0.1。启动前已核对镜像摘要、宿主端口、挂载、CPU、内存、PID 上限和 Docker 数据根目录。本轮没有安装新的 AgentOS 后台服务。上游 PHP、JVM、Go 和 JavaScript 运行时均属于目标软件。

[Dolibarr 上游镜像和部署](https://github.com/Dolibarr/dolibarr-docker) · [Apache OFBiz 官方容器说明](https://ofbiz.apache.org/cloud-marketplaces.html) · [GoEasyERP 对应版本及架构](https://github.com/hansjlachmann/goeasyerp/tree/v0.1.219)


## 停止状态与按需复启

四个项目在完成验证后分别执行 `docker compose stop`。在 Fedora WSL 以 `agentos` 用户进入下面的目录，用已验证的专用 Engine 和同一套持久卷复启。按需将 `product` 改为 `dolibarr`、`ofbiz`、`goeasyerp` 或 `erpnext`。命令会沿用现有凭据，ERPNext 的站点初始化作业会检查现存站点。

```bash
. /home/agentos/.local/share/agentos-discovery-lab/lab-env.sh
product=erpnext
cd "/home/agentos/.local/share/agentos-discovery-lab/heterogeneous/$product"
docker compose --env-file images.env up --pull never -d
docker compose --env-file images.env ps
```

四个项目的容器状态及留存卷见[停止回执](evidence/hetero-stopped.json)。
