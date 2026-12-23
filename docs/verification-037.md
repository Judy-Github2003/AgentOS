# AgentOS 0.3.7 · 桌面接入实测

本机 Windows x64，2026-12-23。程序源码提交 [75df8eb](https://github.com/Judy-Github2003/agentos-p0/commit/75df8eb753ea9d15b76b84a7b0a24f6500b99c62)。本次预览沿用已经核验的 Windows 包。下面的数字来自隔离测试记录，测试只使用合成内容。

## 提交了几次

我们在独立 Windows 桌面启动测试表单，用 Codex CLI 0.179.0 的 App Server 连接本机桌面 MCP。它发现 23 个工具。脚本通过正式工具接口发出 12 次调用，其中一次批量执行了填写、勾选和提交三步。脚本随后核对选中状态、反向条件和回执，再用原操作号重放整批请求。

表单所在进程单独记账。第一次提交和重放后得到完全相同的三行。

```text
SKU:13
Alpha:True
Finish
```

第一行是商品编码的字符数，第二行是勾选状态，最后一行表示提交。只有一个 Finish。这里验证的是给定请求下的执行行为，模型推理轮次为 0。

**反例**　换一个按钮，让程序记账却不显示预期回执。第一次请求返回以下内容。第二次同号请求返回原结果，`replayed` 变为 `true`，独立记录只有一次 Drop。复用同一操作号但更换参数会被拒绝。更换操作号可能再做一次，结果未知时务必先查账。

```json
{"businessVerified":false,"events":2,"operation":"unknown-test","reason":"unconfirmed","replayed":false,"status":"UNKNOWN","steps":[{"dispatched":true,"index":0,"method":"uia","outcome":"UNKNOWN"}],"watching":true}
```

[Codex 调用与账本断言](../lab/desktop034/tests/codex-window037.py) · [回执丢失、复用、暂停和断开](../lab/desktop034/tests/agent037.cjs) · [表单程序](../lab/desktop034/tests/Fixture.cs)

## Chrome 的标签真的切换了吗

测试浏览器为 Chrome 159.0.8154.113。每轮使用独立配置和 4 个本地页面，其中两个标签同名。另一个进程核对 Win32 窗口标题及 UI Automation 唯一选中的标签。两轮各有 36 对请求应答与 19 组检查，每轮成功切换并独立确认 6 次。两轮结束后，测试进程均已退出。

早期测试遇到 Chrome 把动态内存用量追加到标签名称，导致控件引用失效。修复后只对 Chrome 标签识别特定格式的尾缀，遇到重名仍停止。两轮复验未触发失效重查。只读连接、同名标签、缺失目标、重复请求和超时均有检查。

两条主流程都通过控件接口执行。另在独立测试表单上单独验证了窗口 PNG 返回能力。自绘控件、虚拟化列表和跨权限窗口需要分别验证。界面已变化不能单独证明服务端已入账。

[Chrome 隔离测试与复算脚本](../lab/desktop034/tests/chrome037/README.md) · [标签匹配实现](../lab/desktop034/src/fast.rs)

## 如何复验

在 Windows x64 开发机上，完成[源码构建](../README.md#构建和自检)后，从仓库根目录运行。下面沿用构建步骤创建的 `$root`。若使用已有解压包，请另设 `$bundle`，并先构建前端。需要 PowerShell 7.4、Node.js、.NET Framework 的 C# 编译器和本机 Chrome。完整 Codex 联调还需要已安装的 Codex CLI。

```powershell
$bundle = "$root/check"
$out = Join-Path $env:TEMP ("agentos-check-" + [guid]::NewGuid().ToString("N"))
./lab/desktop034/tests/Test-Desktop.ps1 -Studio "$bundle/AgentOS-Studio.exe" -Output $out
./lab/desktop034/tests/chrome037/run.ps1 -Studio "$bundle/AgentOS-Studio.exe" -Python "$bundle/live/python/python.exe" -Isolated "$out/Isolated.exe" -Output "$out/chrome"
& "$out/Isolated.exe" (Get-Command node.exe).Source (Resolve-Path ./lab/desktop034/tests/codex-window037.cjs).Path "$bundle/live/python/python.exe" "$bundle/AgentOS-Studio.exe" (Get-Command codex.exe).Source "$out/Fixture.exe" "$out/codex"
```

本次整理复验步骤时，首次从源码编译的测试表单与历史 EXE 摘要不同，校验在派发前中止。测试脚本现按本次编译记录核对两份 C# 源文件、隔离启动器和表单 EXE。请使用同一次本机构建的完整输出，不要混用历史文件或外部清单。复验时新编译的表单通过了 12 次工具调用，刻意混用上次编译的表单则在启动前被拒绝。程序本体未变。

测试使用非交互桌面。隔离启动器不可用时停止，不要在日常桌面直接运行测试表单。

## 回归范围

- Rust 默认测试通过 108 项，其中桌面 27、Studio 41、Notion 27、OpenAPI 13。成包后单独执行升级、Notion MCP、Studio API 3 项测试，合计 111 项通过。未运行独立 Kanboard 环境、Debian 安装和联网 Notion 401 检查。
- 5 组模拟前端测试及前端与编译后 Studio 联调通过。控制台无界面 API 完成 49 次调用，覆盖 23 个方法。这组方法与上文的 23 个桌面 MCP 工具分开统计。
- Windows ZIP 的 1,342 项文件摘要逐项核对通过。单独复制 EXE 曾因缺少 WebView2Loader.dll 启动失败，试用时应完整解压。Windows 程序未做 Authenticode 签名。

| 交付物 | SHA-256 |
| --- | --- |
| AgentOS-MCP-Console-0.3.7.zip | `149cb8ad5c215ce65f6620ca7f74b4be1789219039d1b56a0d9e047999965a14` |
| AgentOS-Studio.exe | `0a14ee9a771d340f5ab41adffc9495960c43fb84b08d7591bbdcf5273e25edc5` |
