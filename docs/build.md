# AgentOS 开发指南

Windows 客户端当前提供 [0.5.4 公开预览包](https://github.com/Judy-Github2003/AgentOS/releases/tag/agentos-v0.5.4-preview.1)。可核对[构建源码](https://github.com/Judy-Github2003/AgentOS/tree/agentos-v0.5.4-preview.1)与[云端测试](https://github.com/Judy-Github2003/AgentOS/actions/runs/52053268821)。正式更新通道仍为 0.2.9。以下命令从仓库根目录执行。Fedora 桌面上的[无障碍入口](../lab/fedora055/README.md)可以单独安装，无需构建 Windows 客户端。

| 目录 | 包含内容 |
| --- | --- |
| [offline/studio](../offline/studio) · [offline/ui](../offline/ui) | Rust / Tauri 客户端和 React / TypeScript 界面 |
| [lab/discovery054](../lab/discovery054/README.md) | 发现页面关系及编译 MCP。构建包附带 explore.mjs 和 graph.cjs。 |
| [lab/native054](../lab/native054/README.md) · [lab/fedora054](../lab/fedora054/README.md) | 独立原生桌面与 Linux 验证程序，只在隔离实验环境按需运行。 |
| [lab/observed050](../lab/observed050/README.md) | 无接口说明时的网页观察、编译和 MCP 执行。构建脚本按 lab/fedora040/browser 锁文件装配 Playwright，手工打包需要 -BrowserModules 指向其 node_modules。 |
| [lab/business046](../lab/business046) | 选择接口、构建工具包、变更核对和带操作记录的 MCP 进程 |
| [lab/desktop034](../lab/desktop034/README.md) | Windows UI Automation 与 Win32 控件操作、MCP 契约和流程复用 |
| [lab/openapi029](../lab/openapi029) · [lab/notion030](../lab/notion030) | API 描述解析、技能同步、版本授权与检索 |
| [lab/live036](../lab/live036/README.md) · [lab/windows033](../lab/windows033/README.md) | 可选实时助手和 Power Automate Desktop 诊断 |
| [lab/preview029](../lab/preview029/README.md) · [docs/components](./components/README.md) | 独立实验程序与组件资料 |

## 构建和自检

在 Windows x64 开发机上打开 PowerShell，从一个没有同名子目录的工作目录运行以下命令。需要 PowerShell 7.4+、Rust、Windows C++ 构建工具、Node.js 24 和 Git。构建时会联网获取依赖，下载并校验 0.2.8 的基础运行包。每次使用新目录，避免覆盖旧产物。

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Join-Path $env:TEMP ("agentos-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $root | Out-Null
Invoke-WebRequest -Uri "https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.2.8/AgentOS-MCP-Console-0.2.8.zip" -OutFile "$root/AgentOS-MCP-Console-0.2.8.zip"
./scripts/ci029/Build.ps1 -BaseArchive "$root/AgentOS-MCP-Console-0.2.8.zip" -WorkDir "$root/build"
./scripts/ci029/Check-Bundle.ps1 -Version 0.5.4 -PackageDir "$root/build/out" -ExtractTo "$root/check"
```

另可运行 `./lab/fedora040/package.ps1 -OutputPath "$root/AgentOS-Fedora-0.4.6.tar.gz"` 制作 Linux 端源码部署包。详见[节点安装说明](../lab/fedora040/README.md)和[0.4.0 验收](verification-040.md)。

已有解压包时，直接在安装目录执行 `.\AgentOS-Studio.exe --verify-bundle` 检查内置清单。另可执行 `.\AgentOS-Studio.exe --api capabilities` 查看控制台本机 API 的参数和影响。桌面 MCP 的工具清单由 MCP 客户端单独获取。

[隔离测试与结果](./verification-037.md) · [实时助手来源](../lab/live036/THIRD_PARTY.md) · [运行时与第三方许可](../lab/live036/runtime/licenses/Runtime-NOTICE.md) · [Linux P0 实验记录](./p0-start.md)
