# Fedora WSL2 的 eBPF 能力盘点

> 后续已验证本机实际 tracepoint 交付、按范围排除无关进程和具名函数的入口与返回。下文保留首次权限及能力盘点。[三轮内核复测](P0_KERNEL_FOLLOWUP.md)

2026-12-11 14:18（北京时间）在已运行的 `FedoraLinux-45` 上采样。Windows 11 Pro 26H2，WSL 3.0.5.0，Fedora 45（WSL），`x86_64`，运行内核 `6.18.58.1-microsoft-standard-WSL2`。

**阶段结论**　可以确认内核含 BPF、BTF、tracepoint、uprobe 和 cgroup BPF 的基础配置。普通账号无法读取 tracefs 事件清单，也没有有效 capabilities。当前证据支持把 Fedora WSL2 保留为本机实验候选。仍待验证指定测试程序的事件交付、过滤正确性和性能。

## 证据与范围

“运行状态”来自当前挂载、目录权限、账号、工具或内核元数据。“编译配置”是实际运行内核的 `/proc/config.gz`。“实验待测”表示本轮没有进行程序加载、附着或事件收集。以下读取特定于这台机器和本次启动。

| 能力 | 证据与结果 | 可得结论及待测项 |
|---|---|---|
| 内核 BPF | 编译配置 `CONFIG_BPF=y`、`CONFIG_BPF_SYSCALL=y`、`CONFIG_BPF_JIT=y`、`CONFIG_BPF_EVENTS=y`、`CONFIG_PERF_EVENTS=y` | 有内核支持。加载器、验证器接受实际程序以及最终的数据交付待测。 |
| BTF 与 CO-RE | 运行状态 `/sys/kernel/btf/vmlinux` 可由普通账号读取，大小 6,037,569 B。解析头得到 magic `0xeb9f`、version `1`。编译配置 `CONFIG_DEBUG_INFO_BTF=y` | 存在当前内核的类型元数据。针对具体对象的 CO-RE 重定位和跨内核可移植性待测。 |
| Tracepoint | 编译配置 `CONFIG_TRACEPOINTS`、`CONFIG_TRACING`、`CONFIG_FTRACE`、`CONFIG_FTRACE_SYSCALLS` 均为 `y`。root 只读查询 `available_events`，确认 `sched:sched_process_fork/exec/exit`（三项）、`syscalls:sys_enter_openat/read/write/connect/sendto/recvfrom`（六项）、`sock:inet_sock_set_state` | 这些事件名称已注册。系统调用、调度和 socket 状态属于不同事件族。此轮没有观测任何进程的事件。 |
| Uprobe / uretprobe | 编译配置 `CONFIG_UPROBES=y`、`CONFIG_UPROBE_EVENTS=y`。`/sys/bus/event_source/devices/uprobe/type` 为 `9`，tracefs 中有 `uprobe_events` 和 `uprobe_profile` | 内核暴露了 uprobe 接口。入口、返回、调用次数、跨线程次序及符号匹配均待测。若后续采用 BPF，uprobe 是可供 BPF 使用的附着点。 |
| Ring Buffer | 在当前运行内核 BTF 字符串表中精确匹配 `BPF_MAP_TYPE_RINGBUF`、`bpf_ringbuf_reserve`、`bpf_ringbuf_submit` | 有对应标识和函数名。map 创建、事件消费和高负载丢失率待测。 |
| cgroup 过滤 | 编译配置 `CONFIG_CGROUP_BPF=y`。运行状态 `/sys/fs/cgroup` 挂载为 cgroup2。BTF 中有 `bpf_get_current_cgroup_id` | 可作为隔离方案候选。实际要用目标与非目标样本分别验证命中和排除，容器的内核归属还须核对。 |
| tracefs 与 bpffs | `/sys/kernel/tracing` 为已挂载的 tracefs，root:root，模式 0700。目录 `/sys/fs/bpf` 存在，`findmnt -T` 的结果是父挂载 `/sys`、类型 sysfs | 普通用户读取 `available_events` 被拒。当前命名空间没有在该路径挂载 bpffs，因此持久固定对象这一途径尚未就绪。短生命周期实验是否可用另测。 |
| 权限和工具 | `agentos` UID/GID 均为 1000，`CapPrm`、`CapEff`、`CapAmb` 全零。`unprivileged_bpf_disabled=2`，`perf_event_paranoid=2`。已装 `libbpf-1.7.0-2.fc45.x86_64`。普通账号和 root 的 PATH 均未找到 `bpftool`、`bpftrace`、`perf` | 默认账号没有进行这类特权跟踪的依据。内核按程序类型及 attach 路径检查权限，最小权限组合尚未实测。`bpftool feature probe kernel` 依赖的可执行文件缺失。 |

## 复核方式

Windows 使用 `wsl.exe --list --verbose` 与 `wsl.exe --version` 核对发行版、WSL 和内核版本。以下均为 Fedora 内的只读命令。

```sh
uname -a
id
grep -E '^Cap(Inh|Prm|Eff|Bnd|Amb):' /proc/self/status
cat /proc/sys/kernel/unprivileged_bpf_disabled /proc/sys/kernel/perf_event_paranoid
ls -ld /sys/kernel/btf/vmlinux /sys/kernel/tracing /sys/fs/bpf
findmnt -n -T /sys/kernel/tracing -o TARGET,FSTYPE,OPTIONS
findmnt -n -T /sys/fs/bpf -o TARGET,FSTYPE,OPTIONS
findmnt -n -T /sys/fs/cgroup -o TARGET,FSTYPE,OPTIONS
cat /sys/bus/event_source/devices/uprobe/type
zgrep -E '^CONFIG_(BPF|BPF_SYSCALL|BPF_JIT|BPF_EVENTS|DEBUG_INFO_BTF|CGROUP_BPF|UPROBES|UPROBE_EVENTS|FTRACE|FTRACE_SYSCALLS|TRACEPOINTS|TRACING|PERF_EVENTS)=' /proc/config.gz
rpm -q libbpf
command -v bpftool bpftrace perf
```

注册事件的证据来自 root 只读查询 `/sys/kernel/tracing/available_events`，未读取 trace 事件流。BTF 标识来自读取 `/sys/kernel/btf/vmlinux`，按头部的 `hdr_len + str_off` 定位字符串区，在 `str_len` 范围内按 NUL 分隔后精确匹配。[内核 BTF 格式说明](https://docs.kernel.org/bpf/btf.html)

## 环境决策

### 后续独立实测 · Ring Buffer 创建

只读盘点结束后，用[专用 Rust 能力测试](../../probes/ringbuf-capability.rs)在相同内核运行两次。rustc 1.100.1，Linux x86-64 GNU，二进制 SHA-256 为 `4b16a4c2eccdb45dc6335fc2f814b98dac9e997734b94df090c71a7b21cc4289`。程序只申请一张匿名 65,536 B 的 Ring Buffer map，再释放唯一持有的描述符。它没有目标进程参数，也没有附着点。

| 实际执行身份 | 内核结果 |
| --- | --- |
| 普通 agentos，CapEff=0 | 退出码 1，errno=1 (EPERM) |
| 一次性受限上下文，CapEff=`0000008000000000`（仅 CAP_BPF），no_new_privs | 退出码 0，`ringbuf_bytes=65536 created=true released=true` |

这证明本机能在上述权限上下文创建该类型映射。权限按进程临时收窄，没有变动 sysctl、内核或账号授权。另外运行了[专用 Rust 自测](../../probes/ringbuf-selftest.rs)：UID 1000 仅留 CAP_BPF、NoNewPrivs=1，BPF_PROG_TEST_RUN 对固定合成帧运行一次，不附着生产进程、设备或系统 tracepoint。独立的 4096 B Ring Buffer 在调用前、调用后及再次消费时的计数为 0、1、0，用户态精确读到内核发出的固定标记 P0OK。这个测试覆盖本内核的合成事件交付。生产工作负载里的丢失率、按 cgroup 过滤和 syscall 捕获仍未完成。[实测回执](evidence/ringbuf-selftest.json)。[内核 Ring Buffer 语义](https://docs.kernel.org/bpf/ringbuf.html)

Fedora WSL2 足以完成上述静态能力核查。当前没有必须换内核或改用完整 VM 的证据。如果后续在自有样本上以必要权限仍遇到经验证的缺失，或目标容器实际运行在另一内核，应在目标所属的独立 Linux 实验环境验证。Windows 原生进程需使用 Windows 侧接口。容器边界见 [Docker 盘点](P0_DOCKER_INVENTORY.md)。
