# 第一阶段 · AgentOS 代码基线

核验日期为 2026-12-11（上海时间）。聊天起始目录是 `%USERPROFILE%\Documents\ChatGPT\工作效率`，该目录是另一个有未跟踪文件、尚无提交的仓库。实际原型在 `%USERPROFILE%\Documents\ChatGPT\agentos`。

| 本地核验项 | 结果 |
| --- | --- |
| 原型分支和 HEAD | `codex/wsl-desktop-p0`，`0ca56e2f61795245e7a5bd53d7819ee00efdc094` |
| 原型工作区 | `git --no-optional-locks status -sb --untracked-files=all` 仅返回分支行，未提交修改和未忽略的新文件均为空 |
| 本机的 main 和 origin/main | 均指向 `b63f3548e2bf9bec61fb92c33613796c98c6172b`。未 fetch，远端实时值未知 |
| 提交差 | `git rev-list --left-right --count refs/remotes/origin/main...HEAD` 返回 0、1 |
| Discovery 交付位置 | 从上述原型 HEAD 建立 `codex/discovery-lab-p0`，使用独立工作树 `%USERPROFILE%\.codex\worktrees\discovery-lab-p0\agentos` |

## 已有实现与实物证据

| 路径 | 已核对的内容 |
| --- | --- |
| [MCP 服务](../../mcp/agentos_server.py) · [已有契约](../archive/linux-desktop/MCP_CONTRACT.md) | Python stdio。12 个工具覆盖系统信息、截图、窗口列表、控件树/检查/坐标/语义动作/赋值、点击/键入、读事件/等事件。请求绑定桌面实例。 |
| [AT-SPI 后端](../../adapters/atspi_backend.py) · [GTK 样例](../../adapters/gtk_sample.py) | 同时核对样例应用名称和已知进程身份。现有目标匹配条件是专用样例，要支持 ERP 需要明确目标会话和应用范围。 |
| [事件缓冲](../../observer/atspi_events.py) | SQLite 保留 2048 条事件。按实例和 stream_id 管理游标，支持缺口、流重置和过滤。等待超时使用单调时钟，事件记录使用 UTC 时间和 seq。跨进程、内核及浏览器关联还需要单调时间戳、时钟域、关联 ID 和来源。 |
| [桌面监督器](../../desktop/supervisor.py) · [验收入口](../../scripts/verify-wsl-p0.py) | Xvfb、Openbox、私有 D-Bus 会话、目标应用的启动和退出；双实例隔离、跨实例拒绝、资源回收。 |
| [客户端验收](../../tests/mcp_smoke.py) · [调用记录](../evidence/wsl-p0/mcp_calls.json) | 已保存的记录有 52 条调用，包含刻意触发的错误与超时分支，协商协议 2025-11-25，SDK 1.27.1。本轮只读阶段清点了记录。 |
| [性能脚本](../../benchmarks/measure-p0.py) · [原始采样](../evidence/wsl-p0/benchmark.json) | 2 次预热，20 次正式采样，记录 0 次失败。GTK 控件树 P50/P95 为 19.603/23.814 ms，写入加读回为 13.481/18.427 ms，再加事件为 34.998/43.194 ms。范围是该 GTK 样例。 |

当前跟踪树没有 Cargo 工程。将现有行为契约和已保存的验收作为后续 Rust 实现的对照。业务 API、ERP 覆盖率和多来源观测耗时均需新的独立样本。
