# Fedora 实机的日历回执

在 Fedora 45 Workstation 上用 [Radicale](https://radicale.org/v3.html) 3.9.4 验证跨层观察。桌面没有打开新窗口。测试在普通用户独立目录完成，站点只绑定回环地址。每轮使用新的合成日历、账户和预约 ID。系统已有的 Python MCP SDK 1.27.1 提供 stdio，服务使用单独的 venv。这是按照 CalDAV 协议编写的适配器，未声称从未知页面自动生成。

## 实测

两轮各自经 MCP 调用 9 次。每次都是独立实例，第二轮更换了 UID 和操作号。预约内容为 2027 年 2 月 8 日设备交接。以下是两次均观察到的结果。

| 验证 | 实测 |
| --- | --- |
| 查询和预览 | GET 404，然后预览返回 PREVIEW，均未发生目标文件变更 |
| 创建和读取 | 条件 PUT 201，GET 200，标题、日期和唯一标识符匹配 |
| 重复与冲突 | 同号重复返回过往 ACK，同号改参返回 CONFLICT，均未发出业务请求 |
| 服务端禁止覆盖 | 不同操作号试图替换同一资源，If-None-Match 条件触发 HTTP 412 |
| 本地写入结果不确定 | 人为准备一条已占用但未完成的本地操作记录，返回 UNKNOWN，重复提交为零。该对照未注入网络故障 |
| 重启服务 | GET 200，独立读取的单个 ICS 文件在重启前后 SHA-256 一致，服务最终退出 |
| Windows 远程只读 | SSH 启动 Fedora 侧的 MCP 客户端和只读服务，只暴露 calendar_read。两份证据分别返回 HTTP 200。传入错误摘要时，启动服务前即拒绝 |

**系统信号有何用处**　两次初始 GET 404 后，仅看本次 Radicale 子进程的 procfs 写入计数，都能看到 4096 字节增加。因此进程发生写入不能证明日程已保存。对专用日历目录设置 inotify 后，只保留匹配当次 UID 的文件事件，每次正式创建都恰好收到一次 IN_MOVED_TO。该信号显示文件移入目标位置，无法单独证明内容及写入者。通过 API 再读和独立 ICS 原文对照后才确认预约。inotify 的 cookie 是内核分配的移动事件编号。

**内核范围**　普通用户环境中 unprivileged_bpf_disabled 等于 2，sudo 非交互检查需要口令，未安装 bpftrace、bpftool、bcc-tools 和 perf。没有提权，没有改动系统保护。实际收集的是 Linux inotify 和本次启动的子进程 IO 计数，未挂载 eBPF。业务操作号与逻辑请求号在验证工具中绑定，内核信号依据单一目录、唯一事件文件和调用时间窗口配对。未验证并发写同一资源时的归因。独立读文件与业务服务共享存储，并非独立第三方账本。

## 在隔离目录重跑

以普通用户在 Fedora 上执行。需要 Python、带 venv 的环境、MCP SDK 和支持 SHA-512 的 htpasswd。此处命令复制源码目录下的三个 Python 文件，保留已有环境。首次复跑还需从 PyPI 下载固定依赖。系统缺少 MCP SDK 时可使用独立客户端虚拟环境安装 mcp==1.27.1，并把下方客户端 python3 替换为其解释器。

```bash
umask 077
mkdir -p "$HOME/.local/share/agentos"
lab=$(mktemp -d "$HOME/.local/share/agentos/test054.XXXXXXXX")
cp lab/fedora054/{calendar_mcp.py,verify.py,readback.py,requirements-radicale.txt} "$lab/"
cd "$lab"
python3 -m venv venv
venv/bin/pip install --only-binary=:all: --require-hashes -r requirements-radicale.txt
python3 verify.py --radicale venv/bin/radicale --out result
```

验证器只创建测试日程，内容限于简单英文标题和全天日期，未覆盖重复日程、外部提醒、复杂时区或通用 ICS 解析。写入前在专用目录声明操作号，不确定结果不会自动提交。服务启动时生成合成口令并写入本地散列文件，凭据不进入命令行或回执。系统原有账户、代理和其他发行版均无需改动。保留生成的专用目录用于跨机复验。

在 Windows 的 PowerShell 7.4+ 上指定已核实主机指纹的 SSH 目标、本次临时目录和复制到本机的 caldav.json。没有现成公钥时，由 SSH 按正常流程提示登录。不要在参数中携带口令。

```powershell
./lab/fedora054/Read-FedoraCalendar.ps1 -Target $target -LabRoot $lab -Receipt $receipt
```

Windows 校验输入后用 SSH 在 Fedora 上发起 MCP 调用。只读复验会按 UID 和摘要选择已有日程，复制原文和日历元数据到临时目录，使用独立实例校验，完成后关闭并移除临时副本。原始数据目录保持不变。该路径没有把远程 MCP 常驻开放，也没有把握手端移到 Windows。

## 离线核对

```powershell
node lab/fedora054/audit.mjs "$env:USERPROFILE/Downloads/AgentOS-0.5.4-验收/fedora"
```

验收目录的 caldav.json 和 repeat.json 是两轮原始结构化回执。events.jsonl 只抽取第一轮已核对的预约，供统一事件引擎使用。ledger.ics.txt、repeat.ics.txt 保留原始文件字节。ssh-check.json 与 ssh-repeat.json 保存跨机复验。preflight.json 和 initial-mcp-failure.json 保留限制与失败。

首次准备时提前看到了依赖安装报告，尝试在可执行文件就绪前启动，因路径尚不存在而停止。等待实际安装完成后，第一次握手成功但 SDK 未从无参数 dict 类型产生结构化结果，验证器拒绝通过。显式声明结构化返回并为字典指定类型后重新跑满两轮。Python 3.15 上 Pydantic 设置库还会输出 lifespan 类型提示警告，已验证的 stdio 调用未受影响。
