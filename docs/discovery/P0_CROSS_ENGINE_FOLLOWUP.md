# Fedora 对 Windows Docker Desktop 进程的可见性

2026-12-11，Fedora WSL2 中的 bpftrace 在一个由 Windows Docker Desktop 创建的临时 Compose 容器上，捕获到具名自有程序的 exec、7 次 getppid 和 exit。在这个配置下，Fedora 能从内核事件识别该容器进程，但无法用 Fedora 本地 PID 表示它。容器内、Docker Engine 和初始 PID 命名空间给出了三个不同的编号。[原始事件、Compose 配置和恢复回执](evidence/cross-engine-followup.json)

## 如何核对进程身份

在 Fedora 编译一个静态 Rust/musl 程序，将同一个 ELF 复制为本地阳性、阴性和容器三个唯一名称。启动时各自报告自身 PID、命名空间及 cgroup，调用 getppid 七次后退出。容器镜像仅含这一个 ELF，从本地打包导入。观察规则只输出本次指定名称的进程元数据；阴性名有独立的 exec 计数。Docker Engine 记录该容器启动成功、正常退出，应用自身也报告完成。

| 运行位置 | 程序自报 PID | Fedora 本地 PID | 初始命名空间 PID | 主事件流 exec / getppid / exit |
| --- | ---: | ---: | ---: | ---: |
| Fedora 阳性 | 64131 | 64131 | 1500 | 1 / 7 / 1 |
| Docker Desktop 容器 | 1 | 无可用值 | 1574 | 1 / 7 / 1 |
| Fedora 阴性 | 64132 | 64132（独立审计） | 1501（独立审计） | 0 / 0 / 0 |

Docker Engine 报告的 `State.Pid` 为 464。Fedora 观察器对容器的九个事件均从 `get_ns_current_pid_tgid` 收到 `-EINVAL`，本地 PID 字段显示 0；各事件的初始命名空间 PID 均为 1574，内核 cgroup ID 均为 10477。阳性的内核 cgroup ID 为 238。两边自报的 PID 命名空间 inode 不同，启动标识哈希相同。实测据此确认本次跨发行版内核事件可见性。普通 Fedora 用户权限、任意 PID 查询、跨容器进程附加和其他 Docker Desktop 后端均未验证。

## 服务配置与恢复

执行前审查了渲染后的 Compose 配置。它只有一个服务、无挂载、无发布端口、`network_mode: none`、只读根文件系统，运行身份为 65532，全量移除 capability 并启用 no-new-privileges。上限为 0.25 CPU、32 MiB 内存和 8 个 PID，重启策略为 no，无外部镜像拉取。

Desktop 启动后，首次清点有 0 个容器、镜像和卷，只有 bridge、host、none 三个内置网络。测试后按确切 ID 删除本次容器，复核镜像 ID 后删除其标签，清点结果与测试前相同。Desktop 停止命令成功，后台进程数量为零，Desktop Engine 探测退出码为 1，CLI 已恢复至原来的 `default` context。
