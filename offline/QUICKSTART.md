# AgentOS Studio 离线实验版 0.1.0

完整解压交付包后，双击 `install\windows\AgentOS-Studio.exe`。运行环境页的“检查本机”会读取 WSL、虚拟化和磁盘信息。“检查运行时”会启动已导入的 AgentOS-Debian 并读取 Debian 中的 SQLite 状态。

## 首次安装

1. 在已启用 WSL 2 的 Windows x64 电脑中打开 Studio。
2. 打开“离线安装与更新”，输入解压后 `install` 文件夹的绝对路径，点击“校验离线包”，再点击“安装 Core”。预期得到 Core 版本 0.1.0、普通用户 UID 和 journal 为 ok 的结果。
3. 选择“工具与连接”，点击“读取工具”和“调用 runtime.health”。“生成客户端配置”会返回当前 Windows 路径对应的 MCP stdio 配置。移动解压目录后，请重新生成配置。

当前开发机已导入专用发行版，可直接从第 3 步试用。初次安装会拒绝同名发行版或已有的目标目录。Windows 程序使用当前用户的 LocalAppData 保存发行版及管理记录。实验版 Windows 程序使用本地构建，未做产品 Authenticode 签名。包清单使用本地实验 Ed25519 密钥签名。

## Windows 尚缺少组件时

`prerequisites` 中提供 Microsoft 签名的 WSL 3.0.5 x64 MSI 和 WebView2 Evergreen x64 完整安装程序。可从 PowerShell 执行下列命令校验随包文件。在公司管控电脑上，启用 Windows 虚拟化相关功能及完成重启由管理员按现场策略操作。本版本已在具备 WSL 与 WebView2 的 Windows 上验证，干净 Windows 断网首装仍待验收。

```powershell
.\install\windows\agentos.exe runtime verify .\prerequisites
.\install\windows\agentos.exe runtime preflight
```

## 更新、回滚与备份

1. 在运行环境页点击“导出备份”，结果返回 TAR 文件路径和 SHA-256。
2. 在更新页输入同级目录 `update-0.1.1` 的绝对路径，点击“应用更新”检查版本 0.1.1。点击“恢复上一版本”恢复 0.1.0。工具连接占用时，先关闭连接后重试。
3. Core 的记录保存在 `/var/lib/agentos/journal.sqlite3`。每次切换版本前另存 SQLite 快照。WSL 导出的 TAR 可用于读取当时的数据。本版本提供整机导出，图形化还原和卸载流程仍待实现。

## 命令行

从解压目录打开 PowerShell。每条命令返回 JSON，错误信息输出到 stderr。

```powershell
.\install\windows\agentos.exe runtime status
.\install\windows\agentos.exe runtime tools
.\install\windows\agentos.exe runtime tool-health
.\install\windows\agentos.exe runtime host-config
```

MCP 客户端以 `agentos.exe mcp stdio` 建立连接。Core 提供 `runtime.health`、`journal.append` 和 `journal.read`。写入接受 `operation_id` 和 `note`。用同一 ID 重发相同内容会读回原记录，同一 ID 配不同内容会被拒绝。运行环境位于 Debian 13.8 amd64，底层来自固定摘要的官方 slim 镜像。镜像附有本地 APT 仓库、Debian 软件包锁和系统包 SPDX 清单。P1 业务 Runtime 二进制及 Python SDK 随镜像提供，连接实际 ERP 需要对应适配器和业务配置。
