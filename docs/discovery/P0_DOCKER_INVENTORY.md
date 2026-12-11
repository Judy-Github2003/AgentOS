# P0 Docker 盘点

针对 Desktop 的第二次短时启动另验了真实进程。Fedora bpftrace 在本机 WSL2 后端捕获到 Desktop 容器内自有程序的 exec、七次固定系统调用及 exit。Fedora 的本地 PID 查询返回 -EINVAL。服务端、容器内与初始命名空间的 PID 分开记录。[跨引擎验证与恢复](P0_CROSS_ENGINE_FOLLOWUP.md)

> Windows Desktop 补测时本地引擎 29.9.2 有 0 个容器、0 个镜像、0 个卷、0 个 Compose 项目，内置网络为 bridge、host、none。为取当前盘点短暂启动 Desktop，初次初始化创建了 WSL 发行版等本地状态，随后停回原状态并恢复 default context。结果只说明当前存储。[Desktop 原始清单](evidence/desktop-engine-followup.json)

## 现有 Windows 环境

2026-12-11 第一阶段，本机客户端为 Docker CLI 29.9.2、Compose 5.6.1。唯一上下文 `default` 指向本机 `npipe:////./pipe/docker_engine`，`DOCKER_HOST` 和 `DOCKER_CONTEXT` 均未设置。以下命令访问本地管道，均因管道不存在而返回退出码 1。

| 命令 | 无法取得的证据 |
| --- | --- |
| `docker info` | Engine OS、内核版本、运行时、资源和镜像清单统计 |
| `docker ps -a` | 名称、镜像、状态、PID、运行时长、端口及日志路径 |
| `docker compose ls` | 已有 Compose 项目以及是否有获准使用的测试 ERP |
| `docker network ls` | 已有网络名称及归属 |
| `docker volume ls` | 既有命名卷和归属 |

这些清单的值为**未知**。`com.docker.service` 为 Stopped/Manual，采样未见 Docker Desktop、backend 或 dockerd 进程。标准位置有旧设置和数据目录，未发现默认 WSL 数据虚拟盘，用户的 WSL 注册表只列 FedoraLinux-45。仅查看元数据，没有读取设置内容、容器日志或业务库。若数据目录曾迁移，默认路径结果不能排除历史容器。带重启策略的容器可能随 daemon 恢复，因此共享 Desktop 维持原状态。[Docker 重启策略](https://docs.docker.com/engine/containers/start-containers-automatically/)

## Fedora 初始状态与本机端口

Fedora 的 `uname -r` 为 `6.18.58.1-microsoft-standard-WSL2`。检查时没有 `/run/docker.sock`、Podman socket、Docker Desktop WSL 挂载、Fedora 原生 Engine/CLI 或活动容器服务。Windows 提供的兼容入口提示该发行版未开启 Desktop 集成。无法取得 Windows Desktop Engine 的 KernelVersion，两者是否同一内核不可判定。

Windows 已有 PostgreSQL 在 IPv4 和 IPv6 上监听 5432，只查监听元数据。Windows 和 Fedora 均未查到 18069 监听。实验数据库端口限项目内部，Web 使用 127.0.0.1:18069。关闭共享 Desktop 并不妨碍建立另一套实验盘点。

## 独立 Fedora 实验引擎

普通账号实际成功建立新的用户命名空间，具备 65,536 个从属 UID 和 GID。实验所用 Engine 29.10.2 的主机和数据与原 Windows Desktop 分开，使用用户级临时 systemd unit、本地私有 socket 和专属数据根，未启用开机自启。实验包经签名核验后解包到用户实验目录。

在启动任何 ERP 容器前，专属 Engine 实际返回 **容器 0、镜像 0、卷 0、内置网络 3**。它报告 rootless、seccomp、cgroupns 和 systemd/cgroup v2。引擎服务单元自身的 `cpu.max` 为 `400000 100000`、`memory.max` 为 4294967296、`pids.max` 为 1024。容器 scope 与该单元并列，因此这些数字仅限制引擎服务进程组。应用与数据库分别受 Compose 设置且经 cgroupfs 读回的限额约束。

标签对应的索引及 amd64 manifest 均向官方 Registry 获取，内容 SHA-256 与响应摘要相同。拉取前确认的是清单。实验运行状态、项目、容器、网络和卷的实测补充见[实验室记录](P0_ERP_LAB.md)。

| 镜像 | 索引 SHA-256 | Linux amd64 manifest SHA-256 |
| --- | --- | --- |
| odoo:19.0 | `bbd1adfd309c51fe0f37bb5393cd7af7daf4b0618abffefea7809659a33d73a0` | `d0cf9ac7f6c4fd73e73807b157a2343ef6ef0ec2bf1c60a614e455604949b136` |
| postgres:16-bookworm | `cd0e9518bda5f2ea667ff84d22795d089720c883f288e215d97ce57437e8ef37` | `d755a91aff87574a57060f86ecc0d55f83ccb51ceec6ec6f904c1210d018d998` |
