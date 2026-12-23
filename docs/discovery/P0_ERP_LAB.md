# 独立 Odoo 实验室

> 后续通过 Odoo 正常界面启用 Purchase，并完成登记供应商、商品、两笔采购单和两份附件。[采购闭环](P0_PROCUREMENT_FOLLOWUP.md) · [异构 ERP 样本](P0_HETEROGENEOUS_FOLLOWUP.md)

第一目标是 Odoo Community 19 + PostgreSQL 16。使用 Fedora 普通账号的专属无根 Engine。首轮发现只使用专属合成账号和正常用户界面，答案验证另开一轮，以相同业务键对照。ERPNext 的官方 `pwd.yml` 为可销毁的评估设置，可在第二套实验时改为独立卷、回环地址和合成凭据；本次没有启动该系统。[Odoo 官方镜像](https://github.com/docker-library/docs/tree/master/odoo) · [Frappe Docker](https://github.com/frappe/frappe_docker)

## 启动前复核

配置文件为 [compose.yaml](../../lab/compose.yaml)，数据库角色由 [postgres-init.sql](../../lab/postgres-init.sql) 在全新的实验卷首次建立。项目名 `agentos-discovery-lab` 固定。Compose 已在 Windows 客户端离线展开，并在 Fedora 私有目录再次展开核对。

| 对象 | 实际展开的配置 |
| --- | --- |
| Web | Odoo 镜像按 SHA-256 固定，只发布 `127.0.0.1:18069 -> 8069/tcp`。2 CPU、2 GiB、256 PID。 |
| 数据库 | PostgreSQL 镜像按 SHA-256 固定。只连接 internal 数据库网络，没有宿主发布端口。1 CPU、768 MiB、192 PID。 |
| 存储 | 独立命名卷 `pgdata`、`odoo_data`、`addons`，实测卷名为 `agentos-discovery-lab_pgdata`、`agentos-discovery-lab_odoo_data` 和 `agentos-discovery-lab_addons`。只读挂入项目自己的初始化 SQL。Web 与数据库均不挂宿主用户目录或 Docker socket。 |
| 凭据 | PostgreSQL 引导和 Odoo 数据库角色使用两份独立实验 secret。启动用户在 Fedora 私有父目录中生成。Odoo 的数据角色有建库权限、无超级用户和角色管理权限。Odoo 的 db-filter 和实验约定选择 `agentos_lab`；PostgreSQL 的 CREATEDB 本身没有按库名限制。应用登录、Odoo 数据库管理主密码与 PostgreSQL 凭据分别管理。 |
| 生命周期 | 两项服务 restart=no。先等数据库本机接受 TCP 连接，再启动 Odoo。既有 Windows PostgreSQL 和 Docker Desktop 均独立。 |

在工作树根目录可用已装 Windows 客户端只读展开。该命令不需要 Engine 或密码值。

```powershell
docker --context default compose --env-file NUL -f lab/compose.yaml config --format json
```

Linux 运行时采用同样的 lab 与 .local 相对结构，secret 位于 Linux 私有目录。首次运行须确认目标是实验专用 Unix socket，三只卷名和两个网络名没有被其他项目占用，18069 仍可用；复跑须比对 Compose 项目标签并保留原实验数据。镜像独立核验结果见 [Docker 盘点](P0_DOCKER_INVENTORY.md)。

## 已运行的实例

Fedora 和 Windows 两端直连 `http://127.0.0.1:18069/`，在首次建库前均得到 HTTP 200，落在 `/web/database/selector`。Odoo 发布 18069，数据库 healthy，5432 没有宿主端口映射。Engine 的 KernelVersion 与 Fedora 的 uname 完全相同。对本项目两容器，用 Engine PID 在 Fedora 的 /proc 中匹配到带完整容器 ID 的 cgroup，并读到了实际限额。

| 服务 | Fedora PID / 进程启动 tick（采样时） | 实际 cpu.max / memory.max / pids.max |
| --- | --- | --- |
| agentos-discovery-lab-odoo-1 | 6226 / 790365 | 200000 100000 / 2147483648 / 256 |
| agentos-discovery-lab-db-1 | 6061 / 789782 | 100000 100000 / 805306368 / 192 |

两个容器有各自的用户级 Docker scope，cgroup 路径与引擎服务并列。启动时间、挂载目标、网络、日志驱动及项目归属见[运行元数据](evidence/lab-containers.json)。日志驱动为 local，inspect 的 LogPath 为空；盘点没有读取日志正文。

Fedora 实际运行目录是 `/home/agentos/.local/share/agentos-discovery-lab`。启动前展开配置在 `run/compose-reviewed.yaml`，容器清单在 `run/services-metadata.jsonl`。当前实例两次复跑入口成功。该入口只检查并启动已存在的实验服务，WSL 重启后的冷启动分支尚未复测。

```powershell
wsl -d FedoraLinux-45 -- /home/agentos/.local/share/agentos-discovery-lab/start-lab.sh
```

在 Fedora 复核时，加载该目录的 `lab-env.sh`，进入 `lab` 目录，运行 `docker compose ps`。秘钥只保存在 Linux 私有目录。引擎和浏览器均由 Fedora `agentos`（UID 1000）运行，各用独立进程与私有配置。数据库角色与 Odoo 应用登录身份独立管理。此次网页账号由初始化流程创建，保存在 Fedora `/home/agentos/agentos-p0-browser.XsMhit/odoo_test_credentials.json`（0600），仓库不含凭据值；浏览器和 API 认证只使用业务账号字段。
