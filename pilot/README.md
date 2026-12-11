# AgentOS 0.2.0 客户试点

打开交付目录的 `windows/AgentOS-Studio.exe`。依次点击“检查运行时”和“启动并连接 Gateway”。在“工具试用”中调用 `runtime.health`，在“任务与事件”中刷新任务列表。机上试点的 Debian 名称为 `AgentOS-Debian-Pilot`。旧版 `AgentOS-Debian` 使用独立账本和安装凭据。

## 安装与试点接入

Windows x64 需要 WSL 2 与 WebView2 Runtime。本轮正常联网验证。试点安装复用 0.1.0 的已签名 Debian 13.8 基础目录和原版 Rust 切换器。0.2 安装包提供签名增量、Windows 程序与 ACP。盲测和生产认证以各自范围为准，P1 绑定的是两套固定版本的合成 ERP 实验环境。

在交付目录用 PowerShell 运行，BaselineBundle 指向已有 0.1.0 包里包含 manifest.json 的 install 目录。

```powershell
.\online-install.ps1 -BaselineBundle C:\path\to\AgentOS-Offline-0.1.0-Lab\install
```

在已配置 P1 的 Fedora 实验环境中，从本次源代码运行 `bash pilot/lab/qualify.sh`，重新生成试点专属回执。测试使用真实 Odoo/Dolibarr 合成环境，会创建测试订单。通过后可安装受限连接器并显式启用 ACP。

```powershell
.\online-install.ps1 -BaselineBundle C:\path\to\AgentOS-Offline-0.1.0-Lab\install -QualifiedLabCheckout C:\path\to\source -EnableLabAcps
```

ACP 安装与启用分开。每份 ACP 包含已签名能力清单、版本、角色、依赖 SBOM 及 P1 实测回执。实际 ERP 请求仍由已资格验证的 P1 Rust 进程处理。新的 ERP 站点、版本和权限需准备对应发布配置与验证回执。

## Host 与权限

在 Studio 的 AI Host 页预览并写入独立试点配置。在 Gateway 页仅对已授权的试点主体开启采购工作流。凭据在 Windows 用户配置内经 DPAPI 加密。Codex 使用 `bearer_token_env_var`，可通过 `agentos-pilotd.exe with-host codex <程序及参数>` 为该进程注入凭据。DeepSeek 使用官方 MCP 客户端和凭据桥的 stdio 配置，桥转发到同一个认证 HTTP Gateway。Claude Code 提供配置模板。配置文件不含明文 token。

stdio 和 Streamable HTTP 均使用 rmcp。连接页可以登记 HTTPS 或明确端口的 loopback HTTP 上游。默认上游工具仅用于 Studio 本地试用，显式填写允许名单后才以 `external.<连接>.<工具>` 发布给 Host。

## Browser Pack

可选模块使用 Node.js 24.20.0、Playwright 1.57.0、Chromium Headless Shell 143.0.7499.4（revision 1200）。版本锁在 `pilot/browser/package-lock.json`。构建步骤如下。

1. 在 `pilot/browser` 运行 `npm ci --ignore-scripts`。
2. 从 Node.js 官方归档取得 `node-v24.20.0-linux-x64.tar.xz`，核对随版本发布的 SHA-256。
3. 在专用 Debian Pilot 中运行 `bash pilot/browser/install-debian.sh <Node 压缩包> <含 node_modules 的目录>`。需要安装系统包的权限，在线源和版本会显示在终端。
4. 以 `agentos` 身份运行 `PLAYWRIGHT_BROWSERS_PATH=/opt/agentos-browser/chromium /opt/agentos-browser/node-v24.20.0-linux-x64/bin/node pilot/browser/check.mjs <证据目录>`。

## 构建、升级及恢复

- Linux Rust 源码位于 `offline/core`，用 `AGENTOS_CORE_RELEASE=0.2.0 cargo build --locked --release --manifest-path offline/core/Cargo.toml`。P1 ABI、业务契约与 SQLite 操作账本复用基线。
- Windows 依次构建 `offline/ui`、`offline/studio`、`offline/host`、`pilot/gateway`。UI 为 `npm ci` 和 `npm run build`。宿主 CLI 使用 Rust Windows GNU，Tauri 和 Gateway 使用 Rust 1.100.1 gnullvm 及 LLVM-MinGW 20261202。将 Tauri 输出的 WebView2Loader.dll 放在 EXE 同目录。
- 更新前从 Studio 的“运行时”页面导出 WSL TAR。校验签名更新包后应用更新，可从同一页面回滚到上一个 Core 版本。0.2 工作流状态在独立 SQLite 文件内，版本切换后数据留在原发行版中。
- 任务取消只适用于待处理任务。UNKNOWN 先核验原步骤操作键；没有足够外部结果证据时继续保留 UNKNOWN。
- Windows localhost 8765 与 WSL 专用实例用于本地管理。代理、ERP 或 Host 启动错误可查审计与程序日志。VMware 和 Hyper-V 暂为检测路径，VirtualBox 已用独立测试 VM 验证启停。
- Windows EXE 是本地实验版。微软 Authenticode 产品签名和完整离线交付安排在后续阶段。
