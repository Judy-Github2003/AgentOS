# 0.2.8 本机辅助工具实测

本目录验证自有小程序、公开二进制和合成事件。业务项目有自己的对账结果。本目录里的两次请求不能计入业务操作数。

## 从哪看结果

用 PowerShell 7 在本目录执行 `./verify.ps1`，离线校验 17 个文件的 SHA-256、各端事件归属、请求配对和反例。清单用于发现内容变更，不提供第三方签名背书。各文件保留本地回环端口、测试子进程编号和随机实验编号，未包含用户路径、登录凭据或业务内容。原始 JFR 与 .nettrace 只在本机保留，分享包仅收录筛选出的自有事件及原始文件哈希。

| 工具 | 实际结果 | 本轮边界 |
| --- | --- | --- |
| COM Automation | 自有进程内对象用 IDispatch 解析和调用 Preview，回执带实验号。错误名称返回 0x80020006 | 未注册组件，未检查第三方程序 |
| Windows UIA | 限定自有窗口进程号和随机标题。按可访问名称找到按钮，调用 Invoke 一次，读回更新后的名称 | 跨进程语义操作 1 次。未模拟鼠标或键盘 |
| Java Access Bridge | JDK 24.0.2 两端 DLL 均为 24.0.2.0。自有 Swing 按钮的英文角色、名称和可执行属性匹配 | 只读，未设置用户级辅助选项 |
| JFR | 自定义 Decision 记录首次接受和重复两条事件，夹具计数一笔 | 夹具自行发出事件，无数据库提交证明 |
| Collector 0.167.0 | 健康 200，停止后不可达，再启动 200。一次 OTLP POST，导出两条 span | 将上述 JFR 事件投影成 OTLP JSON，由脚本执行转换 |
| Jaeger 2.13.0 | 内存存储。按实验号找到两条 span，逐项核对事件类型、请求、结果、span ID。无关编号返回 404 | Windows 的文件资源为 1.76.0.0，运行版本取可执行程序的 --version |
| DuckDB 2.0.1 | 独立读取 JFR 导出和 Collector JSONL。两次请求配对成功，一次重复决策，零重复事件 | SQL 内另做丢失、重复记录、错操作号、错结果四个反例。全部拒绝。仅重算同源记录，不能证明业务成功 |
| EventPipe | PowerShell 7 子进程的 .NET 10.0.14 发出两个自有事件。微软 TraceEvent 3.1.23 从 .nettrace 解析两条 | 独立实验号，未使用 dotnet-trace 命令行或附加到他人进程 |
| AgentOS CE MCP 0.1.0 | stdio 初始化、获取 8 个工具、调用 ce_status 和 ce_lifecycle。隔离空目录返回 absent，错误的目录结构返回 unavailable | 两次均未核实实时会话，进程访问为 false。订单来自 synthetic:reordered-orders |
| CE 和 Reqable | CE x64 主程序 7.7.0.10621，Reqable 主程序 3.3.4，附带 mcp-server.exe 无文件版本 | 仅检查本机文件。本脚本没有启动这两个客户端或连接真实会话 |
| OleView 和 Accessibility Insights | PATH、常见安装目录及标准卸载记录未找到 | 未安装和启动这些 GUI 工具，COM 和 UIA 自测单独记录 |

这组实验的发现、执行和核验均无截图、OCR、坐标点击、模拟输入或人工操作。UIA 使用一次语义控件调用，发生在执行阶段。COM 调用一次本地只读方法，Java 仅探测按钮。Collector 停止测试仅关闭脚本启动的子进程，恢复后才发出唯一一次 POST。所有监听地址均检查为 127.0.0.1，测试结束后关闭自有子进程。

## 本机重跑

用 Windows x64 的 PowerShell 7 运行下列命令。测试机使用 7.6.9，另需 Windows .NET Framework 4 编译器、JDK 24、tar.exe 及已交付的 CE MCP。默认 JDK 位于用户目录下的 .jdks\openjdk-24.0.2，可用 -Jdk 指定。CE MCP 位置和哈希在 run-ce-offline.ps1 中。

```powershell
./verify.ps1
./run.ps1
```

默认从 %LOCALAPPDATA%\AgentOS-Discovery-Lab\integration-028\platform 读取已有包。首次准备空目录可执行 `./run.ps1 -Fetch`，仅下载 prepare.ps1 固定的四个官方归档并核对 SHA-256，不调用安装程序。每次重跑创建新目录，在输出的 proof- 开头的目录保存复验记录。默认运行不会覆盖本目录中的 evidence。若只想在既有证据上复核 SQL，请进入 evidence 再执行下列命令。

```powershell
$duckdb = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform\duckdb.exe"
& $duckdb -no-agent -no-init -batch -json ':memory:' -c (Get-Content -Raw ..\reconcile.sql)
```

## 调试中发现的问题

- 首次用 PowerShell 调用 TraceEvent 的 Process 方法遇到动态绑定类型错误，改用无参方法反射后能解析真实事件。
- 首次将临时 APPDATA 和 USERPROFILE 设为同一路径时 CE MCP 报 unavailable。修正 LOCALAPPDATA 的目录层级后返回 absent。两种情形都保留为测试。
- DuckDB 2.0.1 拒绝旧版箭头函数语法。使用 lambda 语法后五个分组都得到预期判定。
- Jaeger 对起止时间相同的瞬时事件给出自动修正警告。转换时将每条 span 的结束时间设为起始时间加 1 微秒，复验检查没有警告。该字段只用于适配格式，不能度量性能。

接口及配置参考 [Java Access Bridge](https://docs.oracle.com/en/java/javase/24/access/java-access-bridge-api.html)、[EventPipe](https://learn.microsoft.com/en-us/dotnet/core/diagnostics/eventpipe)、[OpenTelemetry Collector](https://opentelemetry.io/docs/collector/configuration/) 和 [Jaeger 2.13 配置](https://www.jaegertracing.io/docs/2.13/deployment/configuration/)。
