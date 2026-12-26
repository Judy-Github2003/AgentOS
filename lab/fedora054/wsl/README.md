# FedoraLinux-45 WSL 的 eBPF 独立对照

本轮只观测新建合成文件任务的 `aos_append` 入口和返回。与物理 Fedora 的日历测试分开记录。这里没有给实际日历服务挂载 eBPF，也没有测量系统所有写入或业务提交。

本机已有 Windows WSL 管理权限。复用 P0 的 bpftrace 0.27.1，摘要与 [P0 归档](../../../docs/discovery/evidence/kernel-followup.json) 一致。探针使用本次临时目录中的唯一 ELF、固定符号及唯一子进程 PID。加载器在 WSL 中以管理员身份运行，工作子进程为普通 UID 1000。bpftrace 的两个聚合器只计次数，不读取参数、返回值、文件名和文件内容。工作子进程自行提交合成记录，随后父进程只核对文件大小。

| 时段 | 合成写入次数 | 固定长度文件大小 |
| --- | --- | --- |
| 接入前 | 2 | 16 字节 |
| 接入期间 | 7 | 56 字节 |
| 停止后 | 3 | 24 字节 |

两次独立启动都得到 7 次入口、7 次返回。前后两次额外写入批次分别发生在启动和关闭观察进程之外。次数可说明受测函数进入及返回，不能证明返回值或文件内容正确。主阶段文件在同步后由工作子进程查询文件描述符大小，结束后另由控制进程独立查询路径大小。统一事件按每条固定 8 字节换算记录数。每次均释放观察进程并移除 WSL 临时工作目录，不改内核参数、不安装依赖。

在本机已有同一实验发行版、同一路径且同摘要的 bpftrace、Windows Clang 和 LLD 时，从仓库根目录执行以下命令。创建全新的输出目录。

```powershell
$bin = Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab/environment-0.2.4/tools/clang-20261202/bin'
$out = Join-Path $env:TEMP ("aos054-proof-" + [guid]::NewGuid().ToString("N"))
./lab/fedora054/wsl/Run.ps1 -ClangBin $bin -OutDir $out
```

历史验收目录中的 initial.json 是初试。复验前将操作号和请求号提前到启动子进程之前生成，并保留工作子进程的字节数。summary.json 与 events.jsonl 是复验记录。首次和复验使用不同 PID、同一 ELF 摘要。
