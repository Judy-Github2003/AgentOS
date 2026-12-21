# AgentOS Desktop 0.3.4

此 Rust 库由 Windows 版 Studio 调用。完整发布包的入口为左侧「桌面助手」。AI 客户端使用 AgentOS-Studio.exe --desktop-mcp，通过标准输入输出传递换行分隔 JSON-RPC。没有 HTTP 监听器。桌面 MCP 和原有 --pad-mcp 相互独立。

## 接口与边界

| 工具 | 参数 | 返回与影响 |
| --- | --- | --- |
| desktop_status | 无 | 当前所选应用、是否允许操作、session。应用不可用时返回未连接，仍可在 Studio 解除先前选择。 |
| desktop_observe | session 和可选的 since | 交互控件、状态、当前可执行动作和 revision。后续以 revision 作为 since。full 为假时仅返回变化的项和 removed。重新连接、无对应基线或读取被截断时必须替换整个视图。 |
| desktop_guide | session、ref | 在同一控件上绘制约 3 秒的高亮框。位置变化、遮挡或取消会停止。 |
| desktop_run | session、operation、steps | 每个动作使用 ref 和 desired 或 expect。仅支持已发现的 1 到 8 个控件。当前状态已符合目标时跳过。 |
| desktop_stop | session | 解除已选窗口绑定。外部会话可另起一个进程发送，当前 stdio 服务串行处理。Studio 另走独立的停止调用。 |

- 会话由本机界面创建，MCP 无权列出窗口、更换目标或提升权限。会话的范围是当前用户、进程创建时间、PID、应用、窗口句柄和本次选择。信任边界是当前 Windows 用户。相同用户的本地程序能够读写自己的会话文件，未提供多用户沙箱或各 MCP 客户端的独立隔离。
- 连接后，已接入的 AI 可以读到所选应用的控件标签。控件文字属于不可信数据，不应当作指令。原生路径过滤密码框、编辑框和明显含邮箱的标签，不保证控件名称不含个人信息。对照工具会把字段值暂存在该次进程的临时目录中，正常结束即清理。异常断电或外部强制结束不保证清理成功。
- UIA 观察范围为已选主窗口、同一进程内可见的交互控件，最多检查 4,096 个节点、保留 256 个结果。截断时拒绝操作。不同子进程、虚拟化滚动区、自绘界面、系统权限窗口不保证可读。控件引用绑定 UIA RuntimeId、AutomationId、名称、类型、动作和会话。重名或旧引用应重新观察。应用若原地复用完全相同的标识，仍需应用自身的业务 ID 区分对象。
- toggle 与 expand 使用目标布尔值，select 只允许 true。invoke 要求 expect 为本次读取中不存在、调用后唯一可见的交互控件名称。控件状态以 UIA 回读为准。Windows 事件仅用于提示复查。若模型要确认入账，必须另查业务 API 或独立账本。
- operation 限 8 到 80 个 ASCII 字母、数字、连字符和下划线。同号同请求只回放回执，不再操作。同号异参拒绝。发出请求前先持久化操作摘要。超时或部分失败返回 UNKNOWN，禁止自动新建操作号重试。不同操作号不会自动合并。按下两次 Esc、切换到无关窗口或检测到鼠标按键会请求中断，检查发生在动作边界和复查期间，阻塞中的原生调用可能尚未返回。
- 本机目录为 %LOCALAPPDATA%\AgentOS-Studio\desktop034。窗口选择持续到断开或目标失效。操作摘要和结果保留在本机，未上传到云端。
- [agent-desktop 1.4.1](https://github.com/vercel-labs/agent-desktop/releases/tag/v1.4.1) 使用 Apache-2.0 许可证。构建脚本校验归档、EXE 和许可证，打包后只允许固定参数的 snapshot 对照。稳定版未提供可用的 --read-only MCP 开关。默认不开启第三方 MCP。

## 本机验证

使用 Windows x64、PowerShell 7、Rust、Node.js 24。先按仓库根目录的说明构建发布包。以下命令从仓库根目录运行。只在独立临时目录内使用自有 WinForms 测试窗口和合成数据。测试文件不打入客户端。

~~~powershell
$work = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $work
$studio = "$env:USERPROFILE\Downloads\AgentOS-MCP-Console-0.3.4\AgentOS-Studio.exe"
$fixture = "$work\Fixture.exe"
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/out:$fixture" /r:System.Windows.Forms.dll /r:System.Drawing.dll lab/desktop034/tests/Fixture.cs
cargo test --release --locked --manifest-path lab/desktop034/Cargo.toml
node lab/desktop034/tests/windows.cjs $studio $fixture "$work\mcp"
Push-Location offline/ui
try {
    npm run build
    node tests/desktop.cjs
    node tests/desktop-native.cjs $studio $fixture "$work\ui"
} finally { Pop-Location }
~~~

前端测试需要按 scripts/ci029/Build.ps1 在 offline/ui/node_modules/.tc-check 安装 jsdom。desktop.cjs 仅模拟接口。desktop-native.cjs 通过测试桥将构建后的页面连接到真实 EXE 工作进程，未覆盖 Tauri 原生 WebView 传输。windows.cjs 直接启动正式 MCP 并对照独立账本。