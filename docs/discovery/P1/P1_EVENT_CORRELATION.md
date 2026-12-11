# P1 事件关联与观察开销

两批各 100 次真实读取均通过 Rust 独立复算。每次从 Chromium 的测试按钮读取 Odoo 采购订单 P00001，核对记录 ID、状态、未税 25.00、税 3.75 和含税 28.75。每次都有唯一的操作标记、配对的 CDP 请求与响应，以及带相同标记的 Odoo 容器日志。200 个操作各发布 12 个节点。第二批在 Odoo 服务重启之后运行。[首批原始数据](evidence/correlation-raw.json) · [复验原始数据](evidence/correlation-repeat-raw.json) · [可读时间线样例](evidence/correlation-example.json)

## 可以归属到哪个边界

| 验收项 | 实测证据及适用范围 |
| --- | --- |
| Browser | Playwright 点击专用测试页面按钮。页面调用真实 Odoo Web 会话，双方从各自浏览器上下文读到同一采购业务对象。CDP 的 requestId 在各个操作之间唯一，响应与请求逐对匹配。 |
| Docker | 只选择隔离 Compose 项目内的 Odoo 服务。由 Docker inspect 取容器长 ID 和引擎 PID，容器日志提供每次操作标记、处理进程与 HTTP 200。 |
| PID namespace | 从容器 PID 1 和 Fedora 对应进程分别读取命名空间 inode，用 NSpid、启动 ticks、引擎 PID、cgroup 内的容器 ID 交叉核对。首批引擎 PID 为 104993，服务端日志的进程编号为容器 PID 1。重启后的复验另行采集身份。 |
| eBPF | 对协议内新建的单线程自有客户端进程采集 openat 和 connect。每一类的独立内核计数、用户态计数及固定程序的预期计数逐项对账。 |
| Uprobe | 对同一客户端的 p1_owned_step 采集一次入口和一次返回，入口参数等于操作序号，返回值等于序号加七；逐条核对同一启动周期内的先后关系。 |
| 文件和网络 | 每个客户侧预检打开 /dev/null，并连接自己的临时回环监听器。随后浏览器通过本机 HTTP 调用 Odoo，CDP 记录实际业务请求。采集内容限于元数据。 |
| 业务 Operation ID | 协调器为批次和序号生成唯一标记，在同一操作中先完成定序预检，再触发读取；标记通过业务请求 URL 到达 Odoo 服务日志；核验真实响应中的 6 项业务字段。请求 ID、实例及进程映射共同约束归属。 |
| 事件丢失 | 五组开销实验每批合计预期交付 2,000 条，实收 2,000 条，重复、额外及错进程计数均为零。另有 100 个破坏性回放对照，删除与维持总数的重复事件均被拒绝。 |
| 错误归属 | 两批各另起未准入的同二进制、同类业务进程，每批开销实验共运行 50 次阴性操作。10 种回放故障各测试十次，100 次全部拒绝，其中包括同 PID 新启动周期、错误命名空间、跨请求、错业务记录。 |
| 时钟域 | 内核 CLOCK_MONOTONIC 只与同次 Fedora 启动的 monotonic 夹具计时比对。CDP 请求往返只比较同浏览器上下文的 CDP 时钟；Windows Node、容器墙钟和 Fedora 时钟分别保留，跨域依靠操作和请求标识。不同 boot ID 即使数值相同也被拒绝。 |

记录的是一次**只读订单核验**。客户端预检的函数、文件与回环网络事件能够归到该操作；它们发生在固定客户程序中。ERP 内部 Python 函数、数据库写入或逐语句数据库证据均列为 unavailable。Odoo 的日志行与原生采购记录属于服务端证据。浏览器按钮属于实验页面，其业务请求使用真实 ERP 服务及普通 reader 权限。

## 时延、资源和丢失

每批均按正序和倒序各运行一次五组对照。每组 2 个进程，每进程 100 个串行样本。各组固定业务一致，同一账号、同一记录的浏览器联合实验单独计时。下表为**复验批次**两轮合并的最近秩分位数。目标时延是单次夹具操作耗时；目标 CPU 根据执行期间 /proc/<pid>/schedstat 的增量计算；内存取执行后 VmHWM。观察器 CPU 是每次含启动、装载及关闭的平均总秒数，内存采用被等待的探针进程树峰值。LD 库在被测进程内执行，无独立探针进程。[复验完整指标](evidence/correlation-repeat-performance.json) · [首批完整指标](evidence/correlation-performance.json)

| 模式 | 目标 P50 / P95 µs | 目标 CPU µs/次 | 目标峰值 KiB | 接收到行 P50 / P95 µs | 解析入队 P50 / P95 µs | 探针进程 CPU s / 峰值 KiB | 交付 / 预期 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 基线 | 48.84 / 124.48 | 81.61 | 3296 | 无事件 | 无事件 | 无独立进程 | 0 / 0 |
| eBPF 文件与网络 | 37.40 / 77.36 | 61.24 | 3248 | 39.16 / 108.20 | 1.96 / 5.40 | 0.329 / 187104 | 400 / 400 |
| Uprobe 入口与返回 | 81.45 / 316.60 | 128.71 | 3468 | 59.52 / 180.24 | 3.64 / 11.13 | 0.370 / 187944 | 400 / 400 |
| LD_PRELOAD 私有标记 | 54.57 / 152.95 | 82.13 | 3524 | 28.01 / 65.73 | 2.08 / 5.08 | 无独立进程 | 200 / 200 |
| 组合 | 85.25 / 161.19 | 106.71 | 3544 | 47.35 / 134.32 | 2.19 / 6.75 | 0.394 / 190028 | 1000 / 1000 |

复验组合模式从事件产生到解析入队的 P95 为 138.00 µs。首批客户端基线/组合 P50 为 19.21/65.46 µs，复验为 48.84/85.25 µs；并行宿主负载使绝对时延和各组排序发生变化。基线没有事件，丢失率分母为零。以上计数只覆盖固定低并发工作负载，未测饱和吞吐。

100 次完整联合操作首批 P50/P95 为 53.35/63.10 ms，复验为 60.98/79.49 ms。实际 Odoo 请求在 CDP 内部的 P50/P95 分别为 15.33/20.65 ms 和 16.84/25.31 ms。联合操作含测试夹具、进程间调度、按钮操作和业务核验。探针开销表测的是自有夹具，不能用来估算 Odoo 服务进程装探针的开销。

首批 bpftrace 遇到命名空间查询返回 -22 和冗余类型转换告警。正向计数、阴性进程及全量交付核对成功。复验在 PID 换算前按固定夹具进程名筛选，并省去多余转换；五组正式复验诊断告警为零。低层观察仅接受本实验启动、路径匹配的自有子进程，实验结束后关闭探针和浏览器。观察器与业务系统分进程部署。

## 回放、补充来源与发布

- Rust 再计算拒绝缺失、重复、外进程、同 PID 复用、异时钟、CDP ID 错配、命名空间错配、外操作标记、业务对象错误及超出因果区间的事件。十类各十次，全数拒绝。[故障回放](evidence/correlation-controls.json)
- 已实测私有 D-Bus 上一个仅含元数据的自有信号。补充文件还转换了 P1 Dolibarr 盲测 25 条真实页面快照、P0 的 4 条 AT-SPI 历史事件与 1 条嵌入式 Frida Gum 历史摘要。各来源没有共享此次 Odoo 操作标识，均独立列出。[来源和证据引用](evidence/correlation-secondary.json)
- Rust 发布到私有 `AGENTOS_P1_STATE/odoo-p1/timelines/<operation_id>.json`。每份文件 0600，包含 operation_id、erp_instance_id、role、events、coverage，单文件上限 4 MiB。全量核对完成后才发布，每份使用原子新建；同内容重放可继续，冲突会拒绝。Runtime 读取检查文件类型、所有者、权限、大小、实例、角色及操作标识。首批与复验的操作编号分别为 `p1c-ff4bf34522-001…100` 和 `p1c-2980a287aa-001…100`。
- 两批数据的 SHA-256 记录在各自的性能 JSON。每个节点含复核引用；测试时不可取得的身份字段明确写为 unavailable，源时钟写入 clock_domain。Docker 服务运行在此 Fedora 专用引擎上，P0 跨 Docker Desktop 引擎结果没有并入本批。

在 Fedora 实验账号、已启动的本机 P1 Odoo 和 Windows Chrome 环境，从仓库运行以下命令。实测 Windows Node v24.20.0、playwright-core 1.66.0、Chrome 158.0.8127.109。在 Windows PowerShell 可用 `npm.cmd install --prefix (Join-Path $env:TEMP 'p1-blind-playwright-runtime') playwright-core@1.66.0 --ignore-scripts` 重建本地浏览器依赖。只读复算可直接使用冻结的 JSON，无需启动探针或 ERP。

```bash
bash correlation/build.sh
python3 observers/p1/collect.py --repeat
python3 observers/p1/summarize.py --repeat
python3 tests/p1_correlation_negative.py
python3 observers/p1/secondary.py
export AGENTOS_P1_STATE="$HOME/.local/share/agentos-discovery-lab/p1-state"
"$HOME/.local/share/agentos-discovery-lab/p1-build/correlation/debug/agentos-p1-correlation" \
  docs/discovery/P1/evidence/correlation-repeat-raw.json --export
```
