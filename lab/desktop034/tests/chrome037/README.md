# Chrome 桌面 MCP 验收

在 Windows x64 上从真实 Studio EXE 启动独立的 MCP 服务。C# 启动器创建未切换到前台的桌面。Node 启动器为本次测试设置独立的用户和临时目录。Python 核对桌面、父进程、窗口 PID 和二进制身份后用 Windows Job 管理 Chrome 与 MCP 进程。浏览器使用全新配置、空代理、受限域名解析、四个带随机编号的本地 HTML 文件。测试关闭时只清理这个测试 Job 中的进程。

## 运行

需要 PowerShell 7.4、Node.js、Google Chrome、带 pywin32 与 comtypes 的 Windows 版 Python，以及同仓库桌面测试任务编译的 Isolated.exe。可直接使用 AgentOS 的 live/python/python.exe。使用绝对路径传入 Studio 和这些依赖。以下命令在本目录运行，$bundle 指向完整解压目录，$runner 指向已有 Isolated.exe，$output 是独立的验收目录。

```powershell
.\run.ps1 -Studio "$bundle\AgentOS-Studio.exe" -Python "$bundle\live\python\python.exe" -Isolated $runner -Output $output
```

脚本会打印本次结果目录。不要在日常桌面直接启动 test.py。verify.py 只读本地记录，无需打开浏览器或程序。

```powershell
& "$bundle\live\python\python.exe" -I -B -X utf8 .\verify.py $runDirectory
```

## 检查范围

- 经过标准输入输出发送 JSON-RPC，核对工具清单、会话、只读拒绝和停用后拒绝。
- 从 desktop_windows 返回值查找测试窗口，通过 desktop_connect 建立会话并使用 observe、inspect、find。记录控件数量、目标命中及扫描是否截断。
- 两个不同页面使用同名标签。检查重名、缺失、标题子串、已在当前标签的处理。交替切换另两个唯一标题共六次，每次从独立进程核对 Win32 标题及 UIA 选中状态。使用 Win32 IsZoomed 另查最大化、还原。
- 切回原标签后才重复第一条操作号，检查回放不会再次改变窗口。再复用此号请求最大化，预期拒绝冲突。未确认的结果停止执行。
- 计时区间从发送 JSON-RPC 到收到完整回执。它包括服务及内部 worker 耗时，不包含用户输入、云端推理、物理屏幕绘制或后续独立对账。测试不发起模型调用、截图或键鼠注入。
- 原始记录含合成标题、临时窗口引用、已停用的测试会话及本机测试路径。分发证据时只取运行目录顶层的 JSON、JSONL、HTML 和 server.stderr，勿打包 Chrome 临时配置目录。
