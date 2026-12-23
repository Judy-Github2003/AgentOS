# Kanboard 浏览器与 Inspector 复验

本目录只处理本轮本机合成项目，依赖和专用浏览器资料均留在 %LOCALAPPDATA%\AgentOS-Discovery-Lab\integration-028\browser。运行脚本使用 Node 24.20.0 和 Windows Chrome 158.0.8127.109。验收材料只有源码、依赖锁、脱敏记录。看板公开链接带访问参数，只从隔离目录中的 board.url 读取，严禁转发。

## 结果口径

| 路径 | 实际作用 | 边界 |
| --- | --- | --- |
| Inspector CLI → Rust MCP | 列出工具，实调 board_status、task_lookup。按业务操作号比对 API 与只读 SQLite，确认数据库结果 | 脚本只做这两项读取。Inspector 每个方法独立启动一个 stdio 会话 |
| Playwright MCP → Chrome | 用 browser_navigate、browser_snapshot 读取可访问性树中的任务链接和标题。browser_close 关闭专用浏览器 | 标题解析限本轮公开看板的合成短标题。没有截图、OCR、坐标或键盘输入 |
| 只读 MV3 扩展 → Chrome | 读取列号、计数、可见卡片 ID 和标题。核对明细与列头，缺行返回 PARTIAL。拒绝写入工具、额外参数、错误标签和暂停期间读取 | 两条浏览器路径共享同一个页面来源。浏览器不能独立证明写入次数或操作归属 |
| Inspector CLI → Playwright MCP | tools/list 与 browser_tabs 的 list 读取隔离空白标签列表 | 可调用性验证，无业务含义 |
| WebMCP 自有合成页面 | 显式启用实验选项后，重新 tools/list 发现页面注册的工具，调用并比对本轮随机标题 | Chrome 默认配置下没有发现注册接口。合成页面的唯一一次 DOM 按钮调用仅作对照。没有在 Kanboard 中注入 WebMCP |

扩展根据 Browser Bridge 0.2.2 的 scope.js、background.js 和 connect.js 改造。按本次本地公开 URL 的 SHA-256 精确限定范围，校验前台活动标签、顶层页面、公开看板标识、暂停状态和工具参数。扩展、服务工作线程和内容读取器均按本轮分支标为 0.2.8。实验由隔离进程使用浏览器调试管道加载扩展，在 worker 中执行固定 dispatch 入口，再由扩展向隔离内容脚本取数。未连接原工时扩展、Native Messaging 及 Linux 端，也未修改原桥接安装。合成夹具单独测试 URL 变更和隐藏明细。真实看板只做读取。

## 观测记录

| 业务操作号 | 初次写入请求 | 回执 | 复核请求 | Inspector 只读查询 | 两个页面读取结果 |
| --- | --- | --- | --- | --- | --- |
| kb-028-01 | kb-028-req-6 | VERIFIED | kb-028-req-10 | 1 行，API 一致 | #1 Synthetic ticket 028 |
| kb-028-02 | kb-028-req-12 | UNKNOWN | kb-028-req-13 | 1 行，API 一致 | #2 Synthetic recovery 028 |

写入前四列全空。写入后第一列 2 项，明细读取 2 项，另外三列各为 0。第二笔回执由主实验主动丢弃，操作历史中未发现后续重发。Inspector 执行的是事后复查，表中请求号来自主实验业务事件。操作号属于业务服务，页面按任务 ID 和标题关联。

| 范围 | 截图 | OCR | 坐标点击 | 模拟输入 | 语义控件触发 | 人工介入 |
| --- | --- | --- | --- | --- | --- | --- |
| Kanboard 工具发现和访问检查 | 0 | 0 | 0 | 0 | 0 | 0 |
| Kanboard 页面读取和核验 | 0 | 0 | 0 | 0 | 0 | 0 |
| 自建 WebMCP 夹具对照 | 0 | 0 | 0 | 0 | 1 | 0 |

## 复验顺序

在本目录使用 PowerShell。脚本仅允许本机 127.0.0.1 的隔离 Kanboard 实例及临时夹具。先由主实验启动实例、生成公开看板入口、编译 Rust 适配器及读取验证脚本。已有依赖时无需重复安装。

~~~powershell
pwsh -File .\install.ps1
node .\inspector.mjs
node .\webmcp.mjs
node .\board.mjs --fixture
~~~

只有全新空看板在写入前执行以下步骤。当前项目已有任务时，可直接离线核对留存的空基线。

~~~powershell
node .\board.mjs --baseline
node .\inspector-rust.mjs
node .\verify.mjs --baseline
~~~

主实验完成 kb-028-01 和 kb-028-02 后读取结果。verify.mjs 同时读取上级 evidence/kb-028.jsonl，按操作号和请求号对应已完成写入、回执丢失及其只读复核。运行前可先备份本目录的 evidence，重跑同类测试会替换该项 JSON。最后一步只读证据，离线也能执行。

~~~powershell
node .\board.mjs
node .\inspector-rust.mjs
node .\verify.mjs
~~~

## 复验中遇到的问题

- 最早的一次浏览器访问在 PHP 尚未监听时失败。实例可用后单独验证了空看板，保留空结果。
- Inspector 的只读配置和可写目录配置互斥。测试固定使用只读 --config。第一次使用过度精简的子进程环境时 Chrome 拒绝开启调试管道，随后显式转交必要的 Windows 目录环境变量，浏览器配置继续使用独立临时目录。
- 本机 Playwright MCP 0.0.87 的 MCP 服务握手显示 Playwright 1.66.0-alpha-2026-12-10。页面工具随导航动态加入 tools/list，命令行内部的 browser_webmcp_list 没有作为 MCP 工具暴露。采用第二次标准工具发现并调用 webmcp_read_fixture_task，未使用通用脚本求值工具。
- 证据按工具调用和选择器记录。零视觉操作是对这些实验脚本和 MCP 调用清单的统计，不代表对桌面其他程序进行系统级监视。

参考 [Playwright MCP](https://github.com/microsoft/playwright-mcp)、[Inspector](https://github.com/modelcontextprotocol/inspector)、[Chrome WebMCP](https://developer.chrome.com/docs/ai/webmcp) 及 [Chrome 扩展调试协议](https://chromedevtools.github.io/devtools-protocol/tot/Extensions/)。本轮工具版本依据本机安装包、CLI 输出和 MCP 握手核对。Playwright MCP 包标注 Apache-2.0，Inspector 包的 LICENSE 列明 MIT 和 Apache-2.0 过渡条款及文档许可。无第三方依赖随源码分发。
