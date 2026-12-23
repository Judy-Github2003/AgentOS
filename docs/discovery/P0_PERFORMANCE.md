# P0 性能记录

后续补测包括四路线同一联系人冷客户端、受控错误恢复、阶段耗时和客户/服务端资源。每路 20 次，B、C、D 各正确 20 次。A 有 15 次点击到正确记录但把 0 读作 O，另有 5 次超时。另在同一采购单及附件上对浏览器和官方 API 各做 20 次，全部正确。下文保留初次四路线热读原始记录。[四路冷启动](P0_COLD_ROUTES.md) · [整单与附件基准](P0_PROCUREMENT_FOLLOWUP.md) · [eBPF 和 Uprobe 开关](P0_KERNEL_FOLLOWUP.md) · [LD_PRELOAD 开关](P0_LOADER_FOLLOWUP.md)

## 真实 Odoo 联系人读回

同一台机器、同一个实验库、同一条联系人（ID 6），四条路线各尝试 30 次。成功须读对完整名称 `AgentOS P0 Vendor 20261211` 和城市 `P0 Harbor`；两条 API 路线另核对 ID。所有计时均在已登录或已认证状态进行，采用单调时钟和最近秩分位数。

| 路线与计时边界 | 正确读回 | 成功耗时 P50 / P95 | 逐次证据 |
| --- | ---: | ---: | --- |
| A · 详情页刷新至 DOMContentLoaded，内存截图，Tesseract 5.5.5 识别并比对 | 0/30 | 无成功样本 | [OCR 记录](evidence/odoo-ocr-read.json) |
| B · 同一详情页刷新，等待 City 控件，从控件读回两个字段 | 30/30 | 308.035 / 382.775 ms | [Playwright 记录](evidence/odoo-browser-read.json) |
| C · 官方 MCP 客户端通过 stdio 调 Rust 适配器，执行一次正式 RPC 读回；同时采样两项容器 cgroup | 30/30 | 16.142 / 20.573 ms | [Rust MCP 记录](evidence/rust-mcp-read.json) |
| D · 直接调用 Odoo 19 外部 JSON-RPC 的 search_read 并核对结果 | 30/30 | 11.027 / 13.902 ms | [正式 API 记录](evidence/official-api-read.json) |

A 每次都定位到了字段文字，但将两个字段中的数字 0 都读作字母 O。得到错误判定的耗时 P50/P95 为 516.844/654.819 ms。此项计量截图识读环节，本次单项任务没有坐标点击。A、B 使用相同 1280×800 视口和详情刷新条件。C、D 在服务端按完整名称查询同一业务对象，各预热两次，认证从计时中排除；D 的单次独立认证另耗时 279.142 ms。

四组按路线顺序执行，前端渲染、MCP 往返、查询传输与字段核对所做的工作量不同。结果可用于选择这个已验证读任务的入口，不能从差值单独推导 Rust、MCP 或系统观察各自的开销。完整业务流程、冷启动、错点恢复及 eBPF/Uprobe/LD_PRELOAD 开关的独立开销尚缺同条件样本。

## Linux 浏览器的合成对照

测试环境为 Fedora 45 WSL2、Playwright 1.66.0、Chromium Headless Shell 160.0.8195.19。普通账号使用启用 sandbox 的专用浏览器，未用生产 ERP 或外部网络。服务器仅绑定 loopback。先按 label 输入合成供应商名称，点击具名按钮，关掉原 Browser Context 后从新 Context 独立读回。移动组 390 × 844、hasTouch、1 个触点。含 viewport meta 时实际布局宽度 390，无该 meta 的对照为 980。

下表计时口径为**同一回环页面重新加载至 DOMContentLoaded，并通过 role=status 读回已保存的值**，桌面和 H5 交替各采 30 次。P95 使用最近秩。浏览器启动、录入和提交均排除在该计时范围之外。

| 路线和终端 | 样本 | P50 | P95 |
| --- | ---: | ---: | ---: |
| B · Playwright，桌面 | 30 | 19.579 ms | 22.646 ms |
| B · Playwright，H5 触摸视口 | 30 | 19.197 ms | 23.725 ms |

原始合成采样位于 Fedora `/home/agentos/agentos-p0-browser.XsMhit/fixture_h5_results.json`，仓库保留[桌面及 H5 的逐次时长和沙箱证据](evidence/synthetic-browser.json)。现有 GTK 基线的 20 次采样、目标和口径见 [仓库基线](P0_REPOSITORY_BASELINE.md)。两组数据分别用于回归。
