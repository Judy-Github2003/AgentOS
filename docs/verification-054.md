# AgentOS 0.5.4 · 发现、执行与核验

本地 Windows x64 开发版，基线 b267a99。0.5.1 到 0.5.4 的研发内容合并在一个版本验收。现场包括独立的 File Browser、Homebox、Windows 7-Zip 交接单、Fedora 实机日历和 WSL 中的单独 eBPF 对照。只用了合成数据，测试实例均已停止。

## 先看成品

以下步骤需要单独的实验验收目录。GitHub 源码和 Windows 程序包不附带该目录。首次试用可先下载仓库中的 [inventory.openapi.json](inventory.openapi.json)，在「系统发现 → 接口清单」选择文件，查看读写操作、参数和认证要求，无需运行实验站点。

1. 解压完整程序，启动 AgentOS-Studio.exe。进入「系统发现 → 发现与核验」。选择验收目录的 `review/graph.json`，查看自动识别的步骤和候选控件。
2. 在同一位置打开 `review/evidence.json`，查看 6 笔操作。勾选「只看未完整核验的操作」可查看两笔原始结果未知的解压请求。
3. 点「复制核验 MCP 配置」取得绑定当前文件和 SHA-256 的启动配置。在 AI 客户端调用 `evidence.review`，参数为 `{}` 或 `{"operation":"native-01"}`。此工具只读取本地存档。会重新核对每条事件，无法保证提交文件的来源可信，使用前要校验交付摘要。
4. 在「业务工具包」页分别打开 `review/workflow.mcp.json` 和 `review/api.mcp.json`。预览不用登录。重新执行需要独立实例、匹配的版本、地址和测试凭据。账号、令牌、原始数据库和第三方应用未打包。
5. 同机或同级目录解压后可运行验收目录里的「查看核验结果.cmd」。需要标准位置的 Node.js 22+，本机实测 24。该命令启动正式包的只读 MCP，显示重新计算的结果，无须启动网站。

## 真实系统验收

| 场景 | 实际动作与核验 | 工具怎样产生 |
| --- | --- | --- |
| File Browser 2.63.23 | 登录、预览、创建演练目录。换全新名称后再经 MCP 创建，HTTP 200，新进程回读，独立文件系统只多出一个空目录。同号未重发，新号同名未创建 | 初次没有业务文档，先经过对页面的探索。根据已见页面开发单字段创建规则。正式演练由程序从网址、账号、意图与新名称发现控件，自动生成图、规则、workflow.submit 和 workflow.verify |
| Homebox 0.27.1 | 演练样本与正式物品分离。Rust API 工具查无结果，预览，拒绝错误类型，登记 14 件返回 201。新进程重放相同操作号不发送，同号异参冲突。查询、Hurl 和独立 SQLite 核对同一 ID，相同名称仅一条。关停后 quick_check 正常 | 复用 0.5.0 的网页知识，在新的空实例重新观察。人工选择两个成功请求、认证方式与参数名称。方法、路径、类型和 MCP 契约由程序从记录编译。调用阶段走直接 HTTP。登录适配与取得父位置、物品类型的逻辑在该场景测试驱动里 |
| 7-Zip 26.05 Windows GUI | 两次经桌面 MCP 提交，窗口随即消失，两次 UNKNOWN 均未重试。独立复读两份合成交接单，逐列、总数 18 及 SHA-256 相符。旧控件引用被拒后重新绑定 | 通过已有 AgentOS 桌面 MCP 学习路径输入框。提交规则根据实际观察编写。8 条私有用户态 ETW 阶段事件只证明观察器走过对应阶段 |
| Fedora 45 实机 Radicale 3.9.4 | 两轮共 18 次本机 MCP 调用、2 次 Windows 经 SSH 只读复验。日历创建 201、冲突 412、去重、中断记录、重启、独立 ICS 核验。文件目录接收 IN_MOVED_TO | 协议适配器使用 Python MCP SDK 手写。实际使用 inotify 和所启动进程的 I/O 计数。404 查询也产生了 4096 字节写入，说明只靠写入字节判断会出错 |
| FedoraLinux-45 WSL | 自有合成文件程序，两轮各计入 7 次进入和 7 次返回，独立读到 56 字节。前后对照额外执行 2 次、3 次 | 既有 bpftrace 与一次性程序的 Uprobe/Uretprobe。限定本次程序和 PID，只聚合次数。和实机日历是不同测试 |

网页及桌面任务都使用语义控件，未用截图、OCR、坐标点击或系统键鼠模拟。桌面运行在单独的不可见 Desktop。未调用官方 Skydive、CE 或 Frida，未启动本地大模型。代码保留原有 AgentOS Live。实机普通账户没有现成非交互管理员通道，未装标准 eBPF 观测工具，未改安全配置。WSL 中 eBPF 仅用于附加实验，未给日历或 Windows 客户端挂探针。

## 29 条事件如何核对

正式汇总选择 `web/final`、`adapter/final`、`windows-final`、`fedora`、`wsl` 中的 events.jsonl，排除旧版本、早期调试、复测及重复账本。各环境处理各自的任务，没有把平行实验拼成同一次请求。结果为 4 笔 VERIFIED，其中 1 笔是 WSL 独立实验，另有 2 笔 RECONCILED。没有把它们合计成 6 笔自主完成的真实业务。

| 状态 | 解释 |
| --- | --- |
| VERIFIED | 同一操作、请求、对象、目标值有明确执行结果、应用回读和独立记录 |
| RECONCILED | 原始派发未知，独立记录匹配。保留原始 UNKNOWN |
| PARTIAL | 已确认执行，缺少应用回读或独立核验 |
| UNKNOWN | 执行未确认，或关键意图缺失。不可盲目重试 |
| CONFLICT | 请求错配、重复关键事件、对象或数值不同、执行结论矛盾 |
| REJECTED | 收到明确拒绝且没有矛盾的成功记录 |

本轮一个操作对应一个业务请求号。网络重试和多请求事务还需要单独建模。signal 不替代 effect、readback 或 verify。8 组反例包括缺失独立回执、仅有内核活动、请求错配、重复、值错配、对象错配、拒绝和待查。输入文件中伪造的汇总被忽略。DuckDB 按事件重新聚合并检查独立记录数、对象、请求号、值和未知结果。Hurl 是同一 HTTP 服务的第二个客户端，独立业务结果来自数据库或文件。

## 使用命令

以下在 PowerShell 中运行，令 `$app` 和 `$qa` 分别指向完整程序目录与验收目录，用全新输出目录 `$new` 保存结果。浏览器只支持本机回环 HTTP 根地址。凭据只由宿主通过测试进程环境传入。业务 API 运行时使用 AGENTOS_BUSINESS_TOKEN，网页使用 AGENTOS_WEB_USER 和 AGENTOS_WEB_PASSWORD。请勿发送凭据或将凭据写入工具包。

```powershell
$exe = Join-Path $app 'AgentOS-Business.exe'
$new = Join-Path $env:TEMP ('aos-check-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $new | Out-Null
& $exe discover --trace "$qa/web/final/trace.json" --views "$qa/web/final/views.json" --out "$new/graph.json" --recipe "$new/recipe.json"
& $exe compile --trace "$qa/web/final/trace.json" --recipe "$new/recipe.json" --out "$new/workflow.mcp.json"
& $exe promote --trace "$qa/adapter/trace.json" --select "$qa/adapter/select.json" --out "$new/api.mcp.json"
& $exe reconcile --events "$qa/review/events.jsonl" --out "$new/evidence.json"
@{path="$new/evidence.json"} | ConvertTo-Json -Compress | & "$app/AgentOS-Studio.exe" --api business.review --stdin
```

- `explore` 在新的隔离站点先登录和寻找创建入口。默认不提交业务。只在明确传入 `--allow-create` 后真实演练一次。录制期间页面操作可能产生业务副作用，使用独立可复原测试账号。详见[发现流程](../lab/discovery054/README.md)。
- `discover` 离线生成关系图。推断不充分时可只生成图。正式文件站点记录 4 个状态、10 次转换、76 个分状态候选，其中只实际激活过 3 个控件。未证明每个候选都可用。站点登录、额外续期和多写入可能让自动生成停下。
- `promote` 按记录 SHA-256、动作编号、请求序号、审核后的方法和字段名选择参数。只支持成功的 GET 和显式同意的 POST，限定标量字段，拒绝未解出的路径、登录/设置请求和整表单 PUT。样本类型不能证明服务端全部必填条件。API 生成结果为 Rust 运行时读取的声明式工具包，无需为每个系统重编译 EXE。
- `reconcile` 合并 JSONL 事件并计算结果。Studio 和核验 MCP 都重新读取原始事件。接口、网页、桌面和 Linux 的采集程序独立运行，当前按事件文件关联，尚无自动选择探针并持续采集全部应用的常驻服务。

## 构建与回归

- Rust 业务测试 17 项常规通过，另跑 1 项 Node.js 分发测试。Studio 68 项通过，3 项默认跳过。其中成品升级已单独通过，专用 Debian 与 Kanboard 旧环境测试未跑。界面 7 组模拟 IPC、网页观察 9 项、自动探索 12 项、原有语义定位 17 项通过。
- Windows ZIP 覆盖 1471 个清单文件，52 次无界面调用通过，公开 31 个自动化方法。正式包重新生成图、步骤选择规则、浏览器 MCP、API MCP，四个结果逐字节一致。核验 MCP 实调 7 次。0.5.0 观察包的 4 个工具仍可预览。
- 本轮测试使用独立目录，沿用已有构建缓存和校验过的 0.5.0 配套组件。未测试全新机器安装。严格类型检查仍有 13 条旧诊断，涉及 desktop、pack-builder、remote、tool-center，本轮新增页面未增加诊断。Windows 本地开发包未签名，未发布到 GitHub。
- 用源码中的 `node scripts/ci029/Crosscheck054.mjs <程序目录> <验收目录> <全新输出目录> <duckdb.exe绝对路径>` 复验本次二进制和证据。此命令会对照本次 EXE 摘要，不适用于不同的重编译版本。业务路径另见[Windows](../lab/native054/README.md)、[Fedora](../lab/fedora054/README.md)、[WSL](../lab/fedora054/wsl/README.md)。
