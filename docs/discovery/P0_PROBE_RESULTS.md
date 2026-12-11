# P0 自有测试探针结果

> 后续完成五项运行时测试。三次内核实验共交付 111 个系统事件及 9 对函数事件。四个 libc 包装通过四线程对照。Frida Gum 连续五轮有效，Cheat Engine Linux 社区实现对自有内存页通过八项只读检查。首次实验的阴性结果保留在下文。[A、B](P0_KERNEL_FOLLOWUP.md) · [C](P0_LOADER_FOLLOWUP.md) · [D、E](P0_DIAGNOSTIC_TOOLS_FOLLOWUP.md)

2026-12-11 在 Fedora Linux 45 WSL2、Linux `6.18.58.1-microsoft-standard-WSL2`、x86-64 上实测。Rust 自有夹具的文件、TCP、函数及内存状态检查连续 **20/20 通过**。内核 Ring Buffer 分配和进程级动态符号替换分别取得有限正结果。独立 eBPF 函数计数与夹具自身计数不符，Uprobe 业务验收仍未通过。

## 结果与证据

| 任务项 | 实际观察 | 验收范围 |
| --- | --- | --- |
| Rust 自有文件 | 每次进程以 0700 新建专属目录、以 0600 独占创建文件，将 19 字节合成内容写入并关闭，重新打开逐字节比对，最后删除自身创建的文件和目录 | 20 次全部一致；同一可执行文件带一个参数时直接以非零状态退出并留空 stdout |
| Rust 自有回环 TCP | 双端均在本进程，listener 绑定 `127.0.0.1:0`，核对 accept 对端与 client 的本地地址；服务端验证 4 字节 PING，客户端独立读回并验证 4 字节 PONG | 20 次双向校验通过；不接收外部地址参数 |
| 具名函数与自有状态 | 固定输入 2、4、7，调用公开 ELF 符号 `agentos_probe_target`，逐项断言输出 7、13、22；函数内部计数 3。堆结构的标记、最终整数 22 和对象身份均核对 | 输出前后顺序与各个值全部符合预期；未对其他进程读取地址 |
| 动态库 | GNU 目标实际动态链接 glibc；ELF 列出 `getpid@GLIBC_2.2.5`。程序显式调用该入口并与 Rust 的当前 PID 比对 | 20 次一致；具名函数另由 ELF 符号表确认为全局函数 |
| A · eBPF | 同一份专用 Rust 程序尝试创建并关闭 65,536 B 匿名 Ring Buffer。默认 `agentos` 返回 `EPERM`；仅有 `CAP_BPF`、`CapEff=0000008000000000` 的一次性上下文创建并释放成功 | 另一个无附着点的固定 BPF_PROG_TEST_RUN 测试以本地合成帧发送 P0OK，4096 B 匿名 ring buffer 依次读到 0、1、0 条，用户态核对了标记。[完整回执](evidence/ringbuf-selftest.json)。进程创建/退出、文件及 socket 的内核事件逐项交付、按 cgroup 排除非目标仍待测。[证据](P0_EBPF_CAPABILITY.md) · [Rust 源码](../../probes/ringbuf-capability.rs) |
| B · Uprobe / Uretprobe | 经过校验的 bpftrace 0.27.1 仅对自建固定 ELF 的已知符号计数。入口和返回的受限权限尝试报告 attach 失败。使用 WSL 原有 root 权限后，一轮成功报告已附着、测试子进程正常结束，其 `cpid` 和样例 PID 同为 11393，但内核计数均为 0，夹具自身计数为 3 | **未通过**。同一轮没有得到可供核对的内核参数、返回值及顺序。两个独立计数来源不可互换 |
| C · LD_PRELOAD | 私有 GCC 编译自有 C 调用方，库由 Rust 提供。同一自定义 ABI 的三个独立进程分别在基线、仅本次进程使用 LD_PRELOAD、恢复基线的配置运行；`dladdr` 依次识别 `libfixture_base.so`、`libfixture_preload.so`、`libfixture_base.so`，每个进程的 3 次结果均一致 | 证明自有符号替换和下次启动恢复。任务书要求的 openat/read/write/connect 四类包装、并发重入和成本尚未实测。[C 调用方](../../probes/loader/caller.c) · [Rust 动态库](../../probes/loader/fixture_value.rs) |
| D · Frida | 本轮无 Frida 运行记录 | 未取得模块枚举、Hook 或内存区域读取的独立实验结果 |
| E · 内存分析 | 只做本进程已知结构的正常读写和断言 | 自有数据状态已验证。外部扫描、地址关联和写入位置定位无实测结果 |

## 复跑基本夹具

源码只使用 Rust 标准库。以下命令从工作树根目录运行。第一组适用于已有 GNU Rust 和 C 链接器的 x86-64 Linux。第二组采用本机已经验证的私有工具链。

```sh
builddir=$(mktemp -d)
rustc --edition 2024 -D warnings -C opt-level=1 -C debuginfo=1 \
  probes/self_fixture.rs -o "$builddir/self-fixture"
"$builddir/self-fixture"
```

```sh
labtools=/home/agentos/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr
export RUSTUP_HOME="$labtools/rustup" CARGO_HOME="$labtools/cargo"
builddir=$(mktemp -d)
"$CARGO_HOME/bin/rustc" --edition 2024 -D warnings -C opt-level=1 -C debuginfo=1 \
  -C linker="$labtools/link/cc" probes/self_fixture.rs -o "$builddir/self-fixture"
"$builddir/self-fixture"
```

入口拒绝所有命令行参数。每次正常运行输出 15 条 JSONL。独立的 PowerShell JSON 解析按 PID 分组，逐条核对事件顺序、值、来源和单调时间，20 个进程共计 300 条全部符合。每个 `elapsed_ns` 与该进程的启动计时点相对；跨进程对时和 ERP 的业务时间线需单独建立。一次完整原始输出随代码保存。[源码](../../probes/self_fixture.rs) · [实测 JSONL](../../probes/evidence/self_fixture.jsonl)

| 复核项 | 对应本次构建 |
| --- | --- |
| Rust | `rustc 1.100.1 (20ddd0171 2026-11-25)`，`x86_64-unknown-linux-gnu`，LLVM 23.1.5 |
| 工具链来源 | Rust 官方安装器与官方 SHA-256 对照通过，摘要 `b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55`。只在测试账户私有目录安装。另下载 musl 标准库作备用，实测采用 GNU 目标。[官方获取方式](https://rust-lang.github.io/rustup/installation/other.html) |
| 链接与验证 | 从 Fedora 45 下载 GCC `16.2.1-2.fc45.1`、glibc-devel `2.44-1.fc45`、binutils `2.47-1.fc45`、elfutils-debuginfod-client `0.196-1.fc45`。各 RPM 的签名和 SHA-256 均由 `rpmkeys` 校验通过，签名指纹 `4F50 A611 4CD5 C697 6A7F 1179 655A 4B02 F577 861E`。只解包到私有目录，私有链接脚本指向本机匹配的 glibc 及其开发文件。[Fedora 45 发行目录](https://dl.fedoraproject.org/pub/fedora/linux/releases/45/Everything/x86_64/os/Packages/) |
| 普通模式产物 | ELF Build ID `39451856f3f58ea6841ad5e4e107b68d02f3c3bc`，二进制 SHA-256 `d3b17d13af77927ed466bbf3acf6c28cf5604c3ddb8d3cb212623b2e565ca35f` |
| 源码与样例输出 | 源码 SHA-256 `984a4b4ce5f5ba6498684132ad6ccc0130db4252d71aa3945472b2fec2b81be0`，样例 JSONL SHA-256 `056654c90819817f55250db9086324f5fc2ee9e5a23f9010081af475d737d09d` |

## 外部计数的复核

只选本次生成的 ELF 及单个已知函数，计数处理不读取函数参数、内存或网络内容。使用官方 bpftrace 0.27.1 x86-64 发行资产，其 SHA-256 `c8d570302725bd1a3ed2f23bfa8d83dd78bde95daa98856279343052db5799c9` 与官方 release API 提供的摘要一致。工具在私有布局中运行。实验使用既有内核、现有系统设置，一次性特权上下文退出即结束。[bpftrace 发布](https://github.com/bpftrace/bpftrace/releases/tag/v0.27.1) · [进程范围的命令语义](https://bpftrace.org/docs/release_027/cli)

1. 限定 `CAP_BPF` 和 `CAP_PERFMON` 的诊断进程分别尝试入口、返回附着。bpftrace 提示调整 RLIMIT_MEMLOCK 失败，并报告无法附着。该警告未证明附着失败的根因。
2. 以 WSL 原有 root 上下文运行诊断，保持 `no_new_privs`，以 UID 1000、无额外 capabilities 启动自有样例。用子进程 PID 限制计数。含 BEGIN/END 报告步骤的那轮输出为 `own_child=11393`、`kernel_entries=0 kernel_returns=0`、`Child exited with code: 0`。同次样例自身报告 3 次。
3. 为排除样例在附着前已经结束，另用同一 Rust 源码的编译开关 `--cfg agentos_pause_for_parent`，让自身映射后停在 SIGSTOP。独立检查进程状态确为 T、UID 为 1000、CapEff 为 0。上游 CLI 的 PID 定向附着在 tmpfs 位置报告返回探针无法附着；换用 ext4 文件并关闭该工具的多函数附着优化后，同样失败。CLI 未输出底层系统调用 errno。停点专版的 Build ID 为 `7ce02d598bd76777465f3795360bc075bb1678eb`。

另用 Fedora 签名软件包 perf 7.3.8 对专用夹具做了逐进程对照。软件任务时钟约 0.76 ms；cycles:u 和 instructions:u 均报告不支持，对固定入口与返回指令的逐线程硬件计数在启用前被拒。此结果没有提供额外函数命中证据。下轮需要能报告附着路径与内核 errno 的受控验证，才能判断 WSL 内核、权限组合或诊断工具的贡献。普通夹具、map 创建及动态替换均未产生外部函数参数、返回值或调用时序证据。
