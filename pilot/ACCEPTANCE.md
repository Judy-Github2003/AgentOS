# AgentOS 0.2.0 客户试点验收报告

验收日期为 2026-12-11。源码分支 `codex/agentos-pilot-020` 独立建立于 Studio `73dadbef7e6c`，其直接前序为 AgentOS P1 `df272ec`。本机用独立 WSL 2 实例 `AgentOS-Debian-Pilot` 和独立任务账本复用 0.1 的签名升级器。ERP 业务通过本机 Fedora P1 真实合成环境执行。Odoo 与 Dolibarr 的访问继续受已验证的角色权限与发行版匹配检查约束。

## 端到端业务结果

| Host | ERP | 真实采购单 | 状态 | 未税金额 | 税额 | 总额 |
|---|---|---|---|---:|---:|---:|
| Codex app-server | Odoo 19.0.20261203 | P00032，ID 32 | purchase | 30.00 | 4.50 | 34.50 |
| DeepSeek Harness 0.2.2-rc.1 | Odoo 19.0.20261203 | P00033，ID 33 | purchase | 30.00 | 4.50 | 34.50 |
| DeepSeek Harness 0.2.2-rc.1 | Dolibarr 24.0.4 | PO2612-0023，ID 31 | approved | 56.25 | 0.00 | 56.25 |

Codex 通过本机真实 app-server 的 MCP 工具发现、调用接口提交任务。DeepSeek 使用官方 Cordis 组件、MCP 插件与原生执行器，按试点配置通过 stdio 桥进入同一 HTTP Gateway。两者均调用了 `runtime.health` 和同一个 Odoo ACP，也从 Gateway 获得相同的任务契约。验收脚本直接调用这两个 Host 的实际工具接口。交互式模型自然语言决策和两套桌面端前台配置未纳入本次实测。 [Codex](evidence/codex.json) · [DeepSeek Harness](evidence/deepseek.json) · [审计](evidence/host-audit.jsonl)

独立读账号按产品原生 API 逐项核验三张单的供应商、商品、数量、单价、状态、未税金额、税额和总额。三张附件均逐字节匹配，原生采购引用各命中一条。Odoo 新建了一组本轮合成供应商和商品。Dolibarr 使用已经存在的隔离合成供应商和商品，P1 适配器未声明这两个主数据创建能力。 [官方 API 独立回执](evidence/erp-independent.json)

## 按任务包核验

| 任务域 | 实际状态和证据 |
|---|---|
| A. Studio | 运行环境、MCP 连接、工具目录和试用、Gateway、Host、ACP、任务与事件、审计、组件库及设置均有管理入口。EXE 以真实 WebView2 与本机进程交互。stdio 与 HTTP 用真实 Debian Core 实测。上游 HTTP 通过连接目录登记，stdio 使用固定受管 Core。 [Studio](evidence/studio.json) · [截图](evidence/studio.png) · [stdio](evidence/stdio.json) · [上游 Schema 白名单](evidence/upstream.json) |
| B. Runtime | Debian 13.8 / WSL 2 / Rust 0.2.0，SQLite 与 UID 1000 已核验。执行 0.2.0 → 0.1.0 → 0.2.0，原采购任务完整读回。任务工作进程由 Gateway 管理，运行无需 Studio 窗口。WSL 导出 TAR 中的任务 SQLite 已独立打开并读回原订单。 [恢复与版本回执](evidence/recovery.json) · [备份读回](evidence/backup-readback.json) |
| C. Provider | WSL 走正式生命周期。VirtualBox 7.2.20 在单独的测试 VM 上挂用户提供 ISO 并实测无头启动、关闭；Core 自动导入、快照和 Guest 通道属于后续功能。VMware 未检测到，Hyper-V 管理权限不足。 [检测](evidence/providers.json) · [VirtualBox 日志](evidence/virtualbox.log) |
| D. AI Host | Codex/DeepSeek 均从同一认证 Gateway 发现并调用工具，审计区分 Host。Claude Code 提供配置生成。Codex MCP 版本未宣告 resources capability，app-server 在探测可选资源时记录了预期未支持提示。 [审计](evidence/host-audit.jsonl) · [配置备份与回滚](evidence/profile.json) |
| E. ERP / ACP | Odoo 和 Dolibarr 签名包装入测试实例。包中包含角色、能力、精确版本、源码引用、SBOM 和 P1 新回执。通过 ACP 禁用与上一目录恢复测试。两个 ACP 的写操作走 P1 原生接口，独立核验走另外的读账号。禁止直接写 ERP 数据库。测试连接器复用此机已资格验证的 P1 进程，任意 ERP 客户现场安装仍需重新绑定与验证。 [ACP 导入与回滚](evidence/acp-final.json) |
| F. Workflow | 异步提交、状态、事件、结果、列举、待执行任务取消、幂等与并行同键测试通过。相同键并发请求得到同一个任务，不同输入被拒绝。运行时重启将进行中的任务置为 UNKNOWN。写入前中断的任务用原执行键恢复成功；附件写入中断且无法获得充分证据的一例留在 UNKNOWN。P1 另通过真实 Dolibarr 已完成写入后的应答丢失验证。Gateway 的 `task.wait` 提供有界等待，Python SDK 支持按超时轮询。 [恢复](evidence/recovery.json) · [Dolibarr 应答丢失](evidence/dolibarr-reply-loss.json) |
| G. Browser Pack | Debian 安装 Playwright 1.57.0、Chromium Headless Shell 143.0.7499.4 和 Noto Sans CJK SC。测试页成功上传下载同一附件，两个 Profile 的存储隔离，两个真实 ERP 的独立读账号登录后打开采购单。ERP 附件经原生 API 逐字节读回。 [浏览器回执](evidence/browser.json) · [ERP 页面读回](evidence/browser-erp.json) |
| H. Component Library | Studio 有 19 项组件可搜索，仓库包含 Markdown 手册和 12 份 Agent Skills。P0 特权诊断内容沿用受控实验回执。 [组件库](COMPONENTS.md) · [Skills](skills/) |
| I. 网络与依赖 | 联网获取并记录 Debian、Rust、npm、Node、Playwright 依赖。保留锁文件、制品 SHA-256 和基础 SPDX。Windows 本地实验版使用试点签名密钥校验包。正式 Authenticode 产品签名和完整离线化后续处理。 [SPDX](evidence/sbom.spdx.json) · [Debian 包版本](evidence/pilot-debian-packages.tsv) |
| J. 演示链 | Studio 查看实测订单任务；两套实际 Host 请求同一 Gateway 并执行真实 ACP；独立 ERP 读取、Browser 登录、WSL 回滚后原记录读回。没有执行断网验收。 |

## 性能与安全

Codex 并发相同键的两个任务提交在 280 ms 内返回。DeepSeek 的任务提交为数百毫秒。后端合成采购运行约 4–8 秒，具体时间包含 Windows 至 WSL 进程调用及 ERP API 读回。Browser Pack 冷启动 150 ms，测试页上传 92 ms，下载 47 ms。单机样本仅用于试点，不外推生产吞吐。 [工作流与浏览器原始回执](evidence/browser.json)

Gateway 绑定 `127.0.0.1`，不同 Host 凭据经 DPAPI 加密。缺少凭据返回 401，外来 Origin 返回 403。调用审计仅有 Host、工具、时间、耗时和成败。ERP 凭据留在既有实验私有目录。DeepSeek npm 全量 CLI 的依赖审计有上游通报，本轮复测通过官方插件和原生执行器完成，交付包未包含 DSH CLI 及其依赖。生产使用须采用组织批准的部署、发布签名和依赖审计流程。 [安全实测](evidence/recovery.json)

## 交付材料

Windows EXE、受管 CLI、Gateway、签名 0.2.0 Core 增量、两个签名 ACP、Browser Pack 在线安装脚本和源码本地提交均在交付材料中。测试证据目录仅包含合成业务和脱敏审计。 [安装与操作说明](README.md)
