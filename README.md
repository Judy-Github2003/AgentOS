# AgentOS · 让 AI 操作 Windows 软件，并核对结果

**[一页项目介绍](docs/AgentOS-0.3.7-Overview.pdf)　·　[下载 Windows x64 预览版](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.3.7-preview.1)　·　[查看 0.3.7 源码](https://github.com/Judy-Github2003/agentos-p0/tree/agentos-v0.3.7-preview.1)　·　[阅读使用手册](docs/studio-031.md)　·　[查看实测记录](docs/verification-037.md)**

AgentOS 是一个 Windows 控制台。它通过 MCP（模型上下文协议）把本机软件的操作能力提供给 Codex 等 AI 客户端。你可以用已有的 Codex 账户直接交代任务，无需再给桌面工具配置模型密钥。

**让 AI 提交一张表，点完按钮却没收到回执。再点一次，会不会多一条记录？**

AgentOS 让 AI 先查看软件有哪些控件，执行前预览步骤，执行后读回结果。如果无法确认提交是否成功，它会保留操作号并标记 `UNKNOWN`。用同一操作号重发相同请求时，AgentOS 只返回已有记录，避免重复提交。

## 看一次实际操作

在隔离的 Windows 环境里，我们让 Codex 的工具服务操作一张库存表单。

| 操作 | AgentOS 做了什么 | 如何确认 |
| --- | --- | --- |
| 找到目标 | 按进程和窗口标题定位表单，读取可操作控件 | 无法唯一定位时停止，避免选错 |
| 填写并提交 | 预览后，一次调用依次填写商品编码、勾选、提交 | 读回勾选状态，等待回执控件出现 |
| 重发同一请求 | 识别同一个操作号，返回上次回执 | 独立账本只出现 **1 次提交** |
| 另测回执丢失 | 保留未知状态，停止自动重试 | 账本记录了动作，界面仍未确认 |

表单和数据均为测试专用。另用真实 Chrome 做了两轮标签切换，**12 次都由独立进程核对了窗口标题和选中项**。这两条操作流程没有用截图、OCR 或坐标点击。验证覆盖工具执行和结果读回，未评估模型自行规划的成功率。

## 从哪里开始

| 你想做什么 | 打开这里 |
| --- | --- |
| 在 Windows 中选一个窗口，查看控件、编排步骤、复用流程 | **桌面助手**，也可以通过 Codex 直接调用 23 个桌面工具 |
| 了解陌生系统有哪些接口、参数和权限声明 | **系统发现**，导入脱敏的 OpenAPI 3 或 Swagger 2 JSON，先看操作清单和写入风险 |
| 检查本机工具能不能接入 AI | **MCP 工具**，核对程序与连接，复制客户端配置 |
| 让 AI 查阅团队核对过的操作说明 | **Notion 技能库**，预览并开放指定版本。未接 Notion 时可先看 21 份内置技能 |
| 检查本机 Power Automate Desktop | **Windows 自动化**，查看状态、搜索动作、静态校验 Robin 流程 |

## 试一次只读查询

1. 在[预览版下载页](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.3.7-preview.1)的 **Assets** 中选择 `AgentOS-MCP-Console-0.3.7.zip`。GitHub 自动生成的 Source code 只含源码。
2. 这是未签名的 Windows x64 预览版，请用随附的 `.sha256` 核对压缩包。完整解压到一个新目录，保留 DLL 和子目录。双击 `AgentOS-Studio.exe` 即可打开控制台。
3. 想直接从 Codex 调用时，确认已安装 Codex CLI，在解压目录打开 PowerShell，执行下列命令。手动使用控制台可跳过此步。

```powershell
codex mcp add agentos-desktop -- (Resolve-Path .\AgentOS-Studio.exe).Path --desktop-agent-mcp
codex mcp get agentos-desktop
```

在 Chrome 打开两个没有敏感内容的标签页，保持窗口可见。然后在新的 Codex 对话里试一下。

> 用 agentos-desktop 只查看 Chrome，列出能读到的标签名和当前选中项。如果有多个窗口，先让我选。不要切换，也不要截图。

如果能读到标签，再让它“切换到刚才列表里的第二个标签，读回选中状态，重名就停”。首次接入后若工具未出现，重启 Codex。移除接入可执行 `codex mcp remove agentos-desktop`，并关闭已有会话。

### 权限与数据

- **自动选窗**使用 `--desktop-agent-mcp`。连接默认只读，受信任的客户端可以自行开启操作权限，触发真实按钮。若只想开放手选的单个窗口，请仅使用 Studio 提供的 `--desktop-mcp` 配置。
- **控件与截图**。窗口标题和控件文字可能进入 AI 对话。显式调用截图工具会返回已连接窗口的画面。独立实时助手的云端视觉模式另有模型设置和数据传输范围。
- **业务核验**。自绘界面、不同权限的窗口和虚拟列表可能无法完整读取。涉及订单、付款等操作，还需查业务接口或独立账本。结果未知时不要换操作号重发。

## 工程入口

默认分支 `main` 包含完整的 0.3.7 工程。若要对照下载包，请查看[对应版本标签](https://github.com/Judy-Github2003/agentos-p0/tree/agentos-v0.3.7-preview.1)。当前提供 0.3.7 预览包，客户端的正式更新通道仍指向 0.2.9。

| 目录 | 包含内容 |
| --- | --- |
| [offline/studio](offline/studio) · [offline/ui](offline/ui) | Rust / Tauri 客户端和 React / TypeScript 界面 |
| [lab/desktop034](lab/desktop034/README.md) | Windows UI Automation 与 Win32 控件操作、MCP 契约和流程复用 |
| [lab/openapi029](lab/openapi029) · [lab/notion030](lab/notion030) | API 描述解析、技能同步、版本授权与检索 |
| [lab/live036](lab/live036/README.md) · [lab/windows033](lab/windows033/README.md) | 可选实时助手和 Power Automate Desktop 诊断 |
| [lab/preview029](lab/preview029/README.md) · [docs/components](docs/components/README.md) | 独立实验程序与组件资料 |

### 构建和自检

在装有 Windows x64 的开发机上打开 PowerShell，克隆仓库后进入项目目录。需要 PowerShell 7.4+、Rust、Windows C++ 构建工具、Node.js 24 和 Git。构建时会联网获取依赖，下载并校验 0.2.8 的基础运行包。每次使用新目录，避免覆盖旧产物。

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
git clone https://github.com/Judy-Github2003/agentos-p0.git agentos
Set-Location agentos
$root = Join-Path $env:TEMP ("agentos-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $root | Out-Null
Invoke-WebRequest -Uri "https://github.com/Judy-Github2003/agentos-p0/releases/download/agentos-v0.2.8/AgentOS-MCP-Console-0.2.8.zip" -OutFile "$root/AgentOS-MCP-Console-0.2.8.zip"
./scripts/ci029/Build.ps1 -BaseArchive "$root/AgentOS-MCP-Console-0.2.8.zip" -WorkDir "$root/build"
./scripts/ci029/Check-Bundle.ps1 -Version 0.3.7 -PackageDir "$root/build/out" -ExtractTo "$root/check"
```

已有解压包时，直接在安装目录执行 `.\AgentOS-Studio.exe --verify-bundle` 检查内置清单。另可执行 `.\AgentOS-Studio.exe --api capabilities` 查看控制台本机 API 的参数和影响。桌面 MCP 的工具清单由 MCP 客户端单独获取。

[隔离测试与结果](docs/verification-037.md) · [实时助手来源](lab/live036/THIRD_PARTY.md) · [运行时与第三方许可](lab/live036/runtime/licenses/Runtime-NOTICE.md) · [Linux P0 实验记录](docs/p0-start.md)
