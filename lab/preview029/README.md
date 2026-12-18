# AgentOS 0.2.9-alpha.1 · Windows 实验工具

这是和 [Studio 0.2.8](https://github.com/Judy-Github2003/agentos-p0/releases/tag/agentos-v0.2.8) 分开使用的开发预览。11 个 Rust 工程、13 个程序。没有更改 Studio 界面，也不会注册服务或自动写入 AI 客户端配置。仅供授权环境使用，Windows 二进制未签名。

## 安装与自检

1. 在 Windows x64 将预览压缩包完整解压到新目录，保留子目录结构。老版本和数据不必移动。使用 Node.js 24 和 PowerShell 7.2 或以上版本。
2. 在解压目录运行 `node smoke.mjs`。它检查包内文件哈希、四个 MCP 服务的握手、工具清单和错误入参拒绝，在临时目录完成合成对象校验和用户态过滤测试。不连接外部站点。成功时最后一行包含 `"ok":true`。清单能检查文件一致性，无法代替代码签名。
3. 仅按需使用下列工具。MCP 采用标准输入输出，配置 AI 客户端时使用本机完整 EXE 路径，额外参数单独填。没有提供统一的后台服务器。

| 程序 | 用法和限制 |
| --- | --- |
| `clash/agentos-clash-read.exe` | 默认 MCP 工具 `clash_status`，加 `--status` 可单次查询本机 Clash Verge 和内核运行状态。需要 pwsh，不切换节点。 |
| `signals/agentos-win-signals.exe mcp` | 查询 Windows 通知权限。证据接口明确返回未附带回执、未读数量未知，不读取聊天正文。 |
| `stock/agentos-online-stock.exe` | MCP 工具 `inventory_shortage`。传入 `{"mode":"live","limit":5}` 只读访问公开 Northwind 数据并写入本地子目录。只做同源交叉比对。离线复算需另备公开样本，包内没有历史业务数据。 |
| `catalog/agentos-4399.exe` | MCP 工具 `catalog_lookup` 只查公开目录。只传公开游戏名称。依赖系统标准路径中的 Chrome、Node.js 和 Playwright。没有自动操作游戏。 |
| `trial/bin/agentos-discover.exe`、`agentos-action-mcp.exe` | 由下方隔离实验调用。只对临时 Gitea 的合成仓库执行预览、写入和核账。 |
| `objects/fixture.exe`、`judge.exe` | 由自检调用。两轮自有合成对象的代际与多引用判断，包含丢失、重复、乱序等反例。不访问外部进程。 |
| `ebpf-user/agentos-ebpf-user-check.exe` | 用户态解释器测试 6 个固定输入，不代表内核 eBPF 可用。 |
| `etw/agentos-private-etw-check.exe` | Windows 自有 ETW 事件实验，可能依赖本机权限。 |
| `structure/agentos-ui-structure.exe --visible PID` | 指定本人授权应用的进程号，仅分析界面结构。控件不可见时不能推断业务状态。 |
| `download/wg-stream-check.exe` | 低层只读辅助程序。按标准输入传入的本地端口映射汇总连接状态，不修改路由。 |
| `playwright/agentos-playwright-check.exe` | 访客浏览器实验。需要 `PLAYWRIGHT_MCP_CLI` 指向 Playwright MCP 的 cli.js。只验证指定公开页面的编辑器结构，不登录、不提交。结果写到当前目录 artifacts。 |

浏览器依赖的锁文件见源代码 `lab/toolchain028/browser/locks/fast`。需要浏览器功能时，可将其中两个 package 文件复制到解压根目录，然后在根目录执行 `npm ci --ignore-scripts`。只在已授权环境中运行联网工具。

## 本机隔离复验

需要 Git、标准路径下的 Node.js 24 和 PowerShell 7。运行 `pwsh -NoProfile -File trial/repeat.ps1`。首次运行会下载并按固定 SHA-256 校验 Gitea 1.27.3。脚本在回环地址启动临时实例，创建合成仓库，测试成功、拒绝、重复和未知结果，退出后只读比对 SQLite。未知写入不会自动重试。运行记录只留在本机 trial/runtime 和 trial/evidence，含临时实例配置，请勿提交。

## 从源代码构建

在仓库的 lab/preview029 目录使用 Windows x64、Rust 1.100.1（本次为 gnullvm 配合 LLVM MinGW）、Node.js 24 和 PowerShell 7。执行 `pwsh -NoProfile -File Build.ps1 -OutDir D:\AgentOS-preview`，请换成不存在的本地目录。按各工程 Cargo.lock 构建和测试，首次需要联网获取依赖。本地已有缓存时可加 `-Offline`。同目录的工具不依赖更改现有 Studio 的安装位置。
