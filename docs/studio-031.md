# AgentOS MCP Console 0.5.4 · Windows x64

## 发现与核验

打开「系统发现 → 发现与核验」，选择本机的 graph.json 查看页面状态、实际操作、候选控件以及网站发起的请求。候选数量按状态统计，重复出现的控件会多次计入。图中没有执行过的控件尚未得到验证。

选择 evidence.json 时，Studio 从事件记录重新核对操作号、请求号、目标和结果。勾选「只看未完整核验的操作」可查看缺失或冲突项。对账找回表示派发回执未知，但独立记录符合预期。不要重新提交。仅有内核或 ETW 事件不会被视为业务成功。文件的提供者应当可信。

点「复制核验 MCP 配置」可让 AI 客户端用 evidence.review 查询该文件，不需要运行测试站点。工具包仍从「业务工具包」页接入。AgentOS-Business.exe 增加 explore、discover、promote、reconcile 命令，详见源码的 docs/verification-054.md。浏览器自动探索本轮验证了单字段创建目录，其他流程需要单独验证。

## 没有接口文档时怎样接入

从完整 ZIP 解压启动 AgentOS-Studio.exe。「系统发现 → 业务工具包」现在也能读取通过页面观察生成的 JSON。页面观察包会显示来源、证据摘要、操作步数、参数、读写影响和登录要求。选择文件后先核对地址和工具用途，再复制 MCP 配置。此处预览不执行网页操作，也不会将账号写进工具包。

- 现有工具包的目标是本机隔离站点或已获准的本地隧道，使用 http://127.0.0.1 加非特权端口。不要把测试包对准无关站点。
- 运行页面工具需要安装在标准目录的 Node.js 22 或更高版本，以及 Chrome 或 Edge。程序使用独立的无界面浏览器，不共享日常登录。Playwright 驱动随包提供。
- 由 MCP 宿主在进程启动时提供 AGENTOS_WEB_USER 和 AGENTOS_WEB_PASSWORD。只使用与目标匹配的隔离测试账号。请勿把凭据放在命令行参数、操作记录、工具包和聊天里。
- 写入默认只返回 PREVIEW。查看将提交的字段、登录影响和整表单保存风险，确认后再带相同的业务操作号及 _execute=true 调用。若结果为 UNKNOWN，先独立核验，不自动重试。重复操作号不等于当前业务状态，请再查询。
- 观察模式通过控件语义与实际请求结果配合验证。网站可能在登录时同步个人设置。即使只查询业务数据，也可能产生登录和偏好同步请求。
- 录制和编译由 AgentOS-Business.exe 的 observe 与 compile 提供。Studio 支持查看和接入已生成的观察包，未提供自动录制按钮。需要开发自己的工具包时，参见源码内 lab/observed050/README.md。

## 有接口文档时怎样接入

## 把业务接口交给 AI

解压完整 ZIP 后启动 AgentOS-Studio.exe。左侧「系统发现」可以从接口文档创建工具。只想查看已有工具包时，直接进入「业务工具包」并选择 JSON 文件。

1. 在「系统发现 → 接口清单」导入经过脱敏的 Swagger 2 或 OpenAPI 3 JSON。查看每个操作的用途、参数、读写影响及认证声明。文档可能不完整，实际权限需要在测试系统确认。
2. 选择「生成业务工具包」。填入本机测试实例或已连接的 SSH 隧道端口，以及文档实际使用的基础路径。仅支持 http://127.0.0.1 上 1024 至 65535 的端口。端口对应的服务请先核实。
3. 勾选要使用的操作，为每个工具命名并选定可选参数。必填字段自动包含。每包可选 1 至 64 个工具。支持 GET、POST、PUT 和 PATCH 的路径、查询与 JSON 顶层标量字段。复杂嵌套、上传、非 Bearer 认证等需另外适配。
4. 点击「另存为并预览」保存到新文件。核对来源摘要、站点、路径、需要的凭据和每个字段。生成和预览均不访问业务站点。若清单或业务程序缺失，重新解压完整版本。
5. 选择「复制 MCP 配置」，在需要接入的 AI 客户端内配置。配置固定到当前文件 SHA-256。修改文件后需重新核对。需要授权的工具从启动进程环境读取 AGENTOS_BUSINESS_TOKEN，不要把口令或令牌放进文档、工具包、聊天或回执。

写入工具要求唯一业务操作号 _operation。默认仅预览。核对预期影响后，用同一组参数和操作号加 _execute=true 提交。ACK 表示服务返回了成功应答，业务结果仍需单独核验。UNKNOWN 表示缺少可靠结果，先查询账本，勿换号重试。防重复范围是同一台机器、同一回环地址和同一份操作记录目录，跨电脑、清除记录或改端口后不会自动共享。只读 GET 依赖目标服务遵循 HTTP 语义。

在 0.4.6 Fedora 节点中，浏览器空间还支持 browser.learn 和 browser.resolve。前者在当前观察中保存控件特征和认可的别名，后者在重新观察后返回唯一候选或提示停下。两者都不直接触发业务操作。0.4.2 节点继续支持原有五个浏览器工具。


## 连接 Fedora 设备

1. 解压整个 Windows 包。启动 AgentOS-Studio.exe，在左侧选择「远程设备」。使用本机 Windows 桌面时可以直接跳过本节。
2. 先在 Fedora 上按源码包 lab/fedora040/README.md 安装节点。用普通账户在 Windows 终端通过 SSH 连接这台设备，核对主机密钥指纹。控制台只连接本机已信任的主机，使用系统 OpenSSH 的标准密钥路径或输入的密码，不读取自定义 SSH 配置。
3. 选择「添加设备」，填写名称、主机地址、SSH 用户名、端口和节点安装的绝对路径。点击「检查连接」读取资源与入口文件，再点击「验证远程 MCP」。检查与验证各自建立新会话。未选择「在本机加密保存」时，密码每次用完即清空。更换连接目标或清除凭据后，原密码不再用于新会话。
4. 展开需要的服务，复制 Codex 配置到当前用户的 config.toml，再重新加载 MCP。自动接入需要设备密钥或此前选择保存的凭据。配置只含程序路径、设备 ID 和服务名，其他电脑请分别配对。删除设备不会关闭正在运行的外部客户端或删除 Fedora 文件。

| 服务 | 验证通过意味着什么 |
|---|---|
| 工作空间 | 读取容量并实调工作空间服务，不新建应用。设备检查只展示检查时的快照。 |
| 接口发现 | 接收 OpenAPI 或 Swagger JSON，核对操作详情、参数和文档摘要。拒绝直接输入网址，不能执行业务请求。 |
| 计算器 | 在专用会话按按钮名称计算并独立读取显示值。 |
| 文本编辑器 | 在新建的临时文档输入中文，另行读回比对，不保存文件。 |

每次桌面连接都会创建独立的 Xvfb、D-Bus 和临时用户目录。只操作由该会话启动的 GNOME 计算器或文本编辑器。退出连接时自动回收。不要在会话内输入真实个人资料。临时桌面提供显示与应用会话隔离，文件系统和网络仍沿用 Fedora 普通用户权限。结果未知时先核实结果，不能依据 SSH 已连接推断写入成功。

## 用浏览器工作空间操作网站

在「远程设备」选择部署了 0.4.2 的节点，点击「检查连接」。展开「工作空间」，查看浏览器组件及已配置的来源数，并复制 MCP 启动配置给你的 AI 客户端。状态只表示组件与配置可用。网站是否在线、是否已登录、能否办理业务需要另行核验。

1. 节点管理员在安装目录的 `browser/origins.json` 配置授权来源，使用 JSON 字符串数组。每项只写协议、主机和非默认端口。没有路径、结尾斜杠、通配符或登录信息。修改后新建空间生效。未配置时不能打开浏览器工作空间。
2. AI 调用 `workspace.open` 时将 `profile` 设为 `browser`，用 `workspace.call` 传入实际工具。每个空间独占一个名额，并使用全新的临时 Chromium。它不会继承个人 Firefox 或 ChatGPT 登录状态。
3. 用 `browser.open` 打开授权页面，`browser.observe` 读取文字、控件名称和引用。根据最新观察，用 `browser.fill` 填字段，`browser.select` 选条目，`browser.invoke` 触发控件。每次重新观察后更新引用，不自行拼接选择器。
4. 提交之前核对操作和预期影响，提交之后用新的观察核对结果。能读取账本或独立业务回执时再复核一次。没有明确结果就标记 UNKNOWN，禁止自动重复提交。用完关闭空间，未带走的临时状态会丢弃。

适用范围为已授权、使用标准 HTML 控件的网页。当前不支持在浏览器中接管个人登录、自动输入密码、批量下载、任意脚本、跨源弹窗或要求真实键鼠事件的网站。来源清单限制页面访问，不承担跨租户系统隔离。

## 多个 Agent 怎样同时工作

1. 使用 0.4.1 或更高版本的节点，点击「检查连接」或「验证远程 MCP」，查看上一次检查的可用名额。旧版节点保留三项直连服务。
2. 展开「工作空间」，把启动配置分别交给需要的 AI 客户端。每个 Agent 单独连接。每条连接有自己的工作空间列表，每个空间占用一个名额。不同连接可以同时执行，同一条连接内的请求按顺序处理。
3. 先用 `workspace.status` 查看容量，用 `workspace.open` 选择 `editor`、`calculator`、`openapi` 或已安装的 `browser`。每次创建或调用都传入新的 `request_id`。节点会返回 `workspace_id`、工具清单和桌面的 `instance_id`。
4. 用 `workspace.list` 找到本连接开出的空间，用 `workspace.tools` 核对操作及参数，再用 `workspace.call` 传入 `workspace_id`、`request_id`、`tool` 和 `arguments`。桌面操作的 `arguments` 还要带该空间的 `instance_id`。写入后另发读取请求核实内容。
5. 先把需要的结果读回客户端，再用 `workspace.close` 释放空间。临时文档会丢弃。清理字段为 `verified` 时已确认结束。连接正常关闭也会回收本连接的空间。进程被强杀或设备掉电时，需要检查节点回执。

每个安装目录的工作空间入口共用 4 个名额。容量用完时返回 `CAPACITY_FULL`，不会替别人关掉会话。旧版直连服务不参与此计数。会话隔离不限制同一系统账户的文件和网络权限。

同一连接里重复提交相同请求号和参数时返回原回执。参数不同会拒绝。已关闭的空间不会因重发原创建请求而复活。记录只保留在本次连接的内存中。遇到 `UNKNOWN`、连接中断或缺少回执，先独立核对，禁止自动重试写入。

## 直接在 Codex 里用

已接入 agentos-desktop 时，打开一个新的 Codex 会话，在对话里说“用 agentos-desktop 找到 Chrome，列出标签，不要切换”。确认目标后可以说“切到名为「实际标签名」的标签，读回选中状态”。不必打开 Studio、启动实时助手或填写另一份模型密钥。这里由 Codex 理解指令，沿用 Codex 本身的账户和用量。

如果是新机器，在 PowerShell 中进入解压后的目录，执行下面两行。请保留整个目录，移动后需要更新路径。

~~~powershell
codex mcp add agentos-desktop -- (Resolve-Path .\AgentOS-Studio.exe).Path --desktop-agent-mcp
codex mcp get agentos-desktop
~~~

若原会话看不到新工具，请新建会话，仍未出现时重启 Codex。要移除接入，执行 `codex mcp remove agentos-desktop`。已经打开的会话需一并关闭。

- 该入口有 23 个工具。连接默认只读，Codex 能在操作任务中自行指定可操作的窗口，能实际填写和触发按钮。它和 Studio 手动选择的窗口相互独立。只想让客户端使用手选窗口时，请只配置下方的 --desktop-mcp。
- 先按应用名或标题过滤，再核对目标。控件文字可能带有业务信息，返回内容会进入当前 AI 会话。按控件操作无需截图。显式调用 desktop_capture 会把整个已连接窗口的图像交给客户端，可能包含界面上的私人内容。
- 一批可执行 1 至 8 个已发现的控件动作。切换标签按完整名称匹配，重名时停止。支持的软件取决于其公开的 Windows 控件及权限。遇到 UNKNOWN 先查应用记录，不要换操作号重试。界面变化不能单独证明业务已保存。

## 独立实时助手

打开「桌面助手 → 打开指令栏」。文字优先。第一次处于「只指引」模式，点输入框右侧的展开按钮，选择「直接操作」后，输入短指令并按回车。切回目标应用后可用 Ctrl+Shift+Space 再次呼出。连按两次 Esc 停止，或用 Studio 的「停止任务」。退出实时助手会关闭本次启动的引擎。

本机命令支持按窗口标题最大化、还原、最小化，也支持常见快捷操作、滚动和文本输入。多个窗口都匹配时请使用唯一窗口标题。窗口变化通过 Windows 状态读回。按名称切换标签可输入“应用名 切换到「完整标签名」”。目标应用需要暴露标签和选中状态。匹配不到或重名会停止。快捷键和文本派发不代表目标软件已保存数据。对于无法核实的操作先检查目标软件，避免重复提交。

复杂任务需要在「模型设置」连接支持图片的模型并选择执行方式。启用云端模型后，处理复杂指令可能向服务商发送当前画面与控件文字。语音单独配置。请先关掉不需要展示的窗口。原有按窗口编排流程和 MCP 仍独立可用。Live 运行时需要保留 live 文件夹和 Studio 其余文件。

## 桌面助手

1. 解压完整 ZIP，启动 AgentOS-Studio.exe。打开目标窗口，保持未最小化。窗口并排时更方便查看指路标记。
2. 在「桌面助手」选择一个窗口并连接。AI 默认可查看和指路。勾选「允许 AI 直接操作此窗口」后，接入的 MCP 可以操作该窗口，包括触发有实际后果的按钮。使用完点「停止并断开」。0.4.2 沿用 0.3.5 的窗口选择和本地流程目录。
3. 搜索控件。「指给我看」会短暂标出位置。可以直接勾选、选中、展开、收起、填写普通单行文字，或把这些动作加入流程。点击按钮前需指定预期新增的交互控件名。
4. 在「操作流程」里调整步骤顺序和填写内容。先预览，再执行。最多 8 步，每一步使用当前已发现的控件。填写值仅在主动保存流程时随流程明文保存在本机。下次连接同一应用时，载入流程会重新找控件，支持改完内容再预览。
5. 执行过程中，悬浮条和客户端提供暂停、继续、停止。连按两次 Esc 可请求中止。暂停与停止在步骤边界或回读时生效。已发出的动作仍可能生效。若结果未知，请先核对应用记录，系统不会自动重试。
6. 在「接入 AI 客户端」复制 MCP 配置。运行入口为 AgentOS-Studio.exe --desktop-mcp。通过 Windows UI Automation 识别和核对控件。部分标准 Windows 对话框会通过控件句柄直接填写和操作按钮。悬浮条需要可用的屏幕空间，无法避开目标时会隐藏。

## 手选窗口模式的调用说明

先调用 desktop_status，再将 session 传给 desktop_observe。用上次的 revision 作为 since 获取控件变动。full 为真时替换整个视图。desktop_guide 标记控件位置。desktop_preview 查看步骤的效果。desktop_run 需要本次会话、唯一 operation 和 steps。每步传 ref，设置状态传 desired，填写传 text，按钮传 expect。同一请求号不会重复派发。同号异参会被拒绝。仅核验界面效果，不保证业务落账。

desktop_progress 查询阶段和步数。desktop_pause 和 desktop_resume 传 session 和 operation。本机手动暂停必须在本机继续。desktop_stop 断开连接。desktop_recipes 列出本机已保存流程，desktop_resolve 按 id 在当前会话重新定位。填写步骤用 values 数组传入本次参数，按流程步骤排序。MCP 不会取出上次保存在本机的填写内容。

控件名称可能包含业务信息。系统标记的密码框只能指路。原生工具不导出输入框的现有值。用户主动选择的对照功能使用 agent-desktop 1.4.1，只显示统计，其独立临时目录可能短暂包含字段内容。

## 原有能力

保留 0.3.2 对日本区域的 Notion 技能包下载的修复。已在 0.3.1 保存过连接的用户，使用同一 Windows 账户打开新版，进入「Notion 技能库」→「来自 Notion」→「增量同步」即可。无需重新生成令牌。「测试连接」检查索引访问，「本机缓存」显示实际同步的技能数，「允许 MCP 读取」表示已经开放给 AI 的数量。

解压整个 ZIP 到新目录，再双击 AgentOS-Studio.exe。EXE、DLL、labs 子目录和校验清单要放在一起。可保留旧版目录。打开 Studio 不会自动上传本地资料或改动 AI 客户端配置。

## Windows 自动化

从左侧打开「Windows 自动化」。这是针对 Microsoft Store 版 Power Automate Desktop 的本机接入。它不代替微软登录，不更改代理权限，不访问你已保存的桌面流。若只需要动作搜索和 Robin 文本检查，可以保持微软代理集成关闭。

1. 点「刷新状态」查看软件包、命令行、微软 MCP 各自版本和代理集成状态。已连通只表示能读取本机状态。目录数字来自安装包，不能据此判断业务权限。
2. 在「动作目录」里可按英文名或常见中文词检索，最多显示 20 条。语法中的尖括号是参数占位符。
3. 「脚本校验」接受不超过 128 KiB 的 UTF-8 Robin 流程。请先脱敏。微软校验器需要临时文件，操作完成后删除，程序异常退出可能留存。校验不会运行或发布流程。
4. 「复制 MCP 配置」会生成指向本目录的配置，启动参数为 --pad-mcp。只提供 pad_status、pad_search_actions 和 pad_validate_robin。不会自动写入你的 AI 客户端，不会把微软的流程编辑、登录或环境切换接口暴露给模型。

在解压目录用 PowerShell 7 可以直接调用以下接口。第三条将你自己准备的脱敏文本通过标准输入提交。

~~~powershell
.\AgentOS-Studio.exe --api pad.status | ConvertFrom-Json
.\AgentOS-Studio.exe --api pad.search "写入文件" | ConvertFrom-Json
Get-Content -Raw -Encoding UTF8 .\flow.robin | .\AgentOS-Studio.exe --api pad.validate --stdin | ConvertFrom-Json
~~~

微软端如果只显示设置面板、看不到代理选项，请保留原有设置。应用能启动、MCP 能连通、授权有效、业务成功分别判断。此版本没有自动执行或保存 PAD 桌面流的入口。

## 不打开窗口也能调用

在解压目录打开 PowerShell 7。每次 --api 仅执行一项声明过的操作，输出一行 UTF-8 JSON 后退出，不启动 WebView、HTTP 监听或常驻服务。Windows 的图形 EXE 在 PowerShell 里需要把输出接到管道。先读取能力清单，再传参数。

```powershell
.\AgentOS-Studio.exe --api capabilities | ConvertFrom-Json | Select-Object -ExpandProperty result
.\AgentOS-Studio.exe --api notion.status | ConvertFrom-Json
.\AgentOS-Studio.exe --api tools.list | ConvertFrom-Json
.\AgentOS-Studio.exe --api tools.test notion-skills | ConvertFrom-Json
.\AgentOS-Studio.exe --api notion.list local | ConvertFrom-Json
```

### 首次连接与后续调用

1. 若有 AgentOS 专用连接，只需从 [Notion 开发者门户](https://app.notion.com/developers/connections) 的目标连接配置中取得 API 令牌一次。请勿把令牌交给模型、写进配置文件、命令参数或聊天。ChatGPT 的 Notion 授权仅供其自身连接使用。
2. 在此目录运行 `pwsh -NoProfile -File .\Connect-Notion.ps1`。按提示将令牌粘贴到本机隐藏输入处。脚本使用匿名管道给 EXE 传值，验证成功才加密保存，然后同步。若已有连接，只测试并同步。也可以让本地凭据管理器直接通过标准输入将纯令牌传给 `--api notion.connect --stdin`，无需脚本。只支持该 Windows 账户，已有连接禁止静默覆盖。
3. 以后可以直接执行 `--api notion.test` 和 `--api notion.sync`。首次验证时，连接必须已获目标技能数据库或页面的访问权。使用 `notion.status` 查本机状态，只有 checkedOnline 为 true 才代表本次已联网成功。cachedCount 是已缓存技能数，enabledCount 是已向 MCP 开放的数量。
4. 默认 MCP 提供 notion_skill_search 和 notion_skill_read。需要 AI 测试和同步时，在 `labs\notion\agentos-notion-mcp.exe` 的启动参数加 `--manage`，也可展开「本机 MCP 接入」勾选「允许客户端检查连接和同步技能」再复制配置。管理模式额外提供 notion_status、notion_test、notion_sync，三者均无参数。不要在该服务传入令牌。MCP 无法通过请求改变启动模式，不能给自己授权或清除连接。

### 可调用范围

| 操作 | 参数和作用 |
| --- | --- |
| desktop.status | 查询桌面助手的连接方式和当前会话 |
| desktop.observe --stdin | 输入带 session 的 JSON，取回当前窗口可见控件 |
| desktop.stop --stdin | 输入带 session 的 JSON，停止并断开 |
| pad.settings | 只读核对已打开的设置面板，不修改偏好 |
| capabilities | 返回全部 29 个操作的名称、参数、标准输入类型、前置条件、联网与写入说明 |
| remote.list | 列出本机设备、上次结果与四项 MCP 启动参数，不返回凭据 |
| remote.save --stdin | JSON 中传 node，字段为 name、host、user、port、root。编辑时附 id |
| remote.probe --stdin / remote.verify --stdin | 传 id，可选 password 和 remember。probe 检查 SSH 与文件，verify 会启动隔离应用并核对结果 |
| remote.forget --stdin / remote.remove --stdin | 传 id，分别清除本机凭据或移除设备 |
| pad.status、pad.search、pad.validate | 查询状态、检索微软本机动作和校验流程，详见上文 |
| tools.list、tools.test | 查看内置服务，或按 id 检查程序摘要及握手。协议通过不保证外部业务可用 |
| environment.catalog、environment.dependencies | 查本机内置目录，或给出一个或多个组件 ID 查依赖安装顺序。不会发起安装 |
| openapi.inspect --stdin | 接受最大 2 MiB 的 UTF-8 JSON。不会下载网址或执行业务 |
| notion.status、notion.test、notion.sync | 查看本机情况、检查在线连接、增量同步 |
| notion.list local、notion.list notion | 操作员查看内置或已缓存的全部技能元数据，包含未向模型开放的项目 |
| notion.preview、notion.enable、notion.disable | 依次传入 id 和 version。预览正文、允许或关闭指定版本的本机 MCP 读取。内置技能不可直接授权 |
| notion.connect --stdin | 首次导入，成功后加密保存 |
| notion.replace --stdin --confirm | 更换连接。验证新令牌后会清空旧缓存与授权 |
| notion.disconnect --confirm | 清除本机令牌及缓存，不修改云端 |

操作员接口遵循当前 Windows 用户的文件权限。请勿把不受限制的命令执行权限交给不可信模型。JSON 成功时包含 ok、version、result，失败时包含 ok、version、error。退出码 0 代表成功，1 代表业务失败，2 代表参数错误，3 代表尚未配置。状态包括 unconfigured、not_synced、empty、cached、blocked。空结果、访问失败和同步未执行要分别处理。

即使 Notion 中给连接开通了插入和更新能力，本版这 29 项操作仍不写云端。要向模型提供技能正文，请先逐项核对来源和内容。

## 让 AI 复用一份经过核对的操作说明

1. **先看现有技能。** 打开「Notion 技能库」→「内置技能」。这里有 21 份来自 AgentOS 项目的 SKILL.md。搜索并选中一份，例如 workflow-verification，核对它所要求的权限、步骤和证据。两份同名文件按来源区分。
2. **把需要共享的内容放入 Notion。** 有现成技能可以跳过。点击「导出 SKILL.md」，检查并去掉内部路径、账号、客户数据等敏感内容。在 Notion 的 Library → Skills → More ways to add a skill → Upload skill 手动上传。仅导出正文，不带附件或依赖程序。详见 [Notion 技能库使用说明](https://www.notion.com/help/create-and-manage-skills)。
3. **只给需要的读取权限。** 在 [Notion 开发者门户](https://app.notion.com/developers/connections) 为目标工作区创建内部连接，开启 Read content，把需要的技能库分享给该连接。[内部连接说明](https://developers.notion.com/guides/connections-and-tokens/internal-connections) 中列出了相应权限要求。若使用个人访问令牌，可见范围随账号变化。
4. **在本机同步。** 回到「来自 Notion」，把令牌只粘贴在本机的令牌框，点「保存并验证」→「增量同步」。不要发到聊天里，也不要填进 MCP 配置。连接验证只检查能否读取索引，实际同步数量请看「本机缓存」。普通笔记或数据库行不会被当作技能。
5. **选择 AI 可以读的版本。** 查看正文，确认无误后点「允许 MCP 读取」。同一 Windows 账户下，连接这个 MCP 的客户端共享已授权的技能。内置文件只供手动预览和导出，未经选择的 Notion 技能不会进入 MCP 搜索结果。
6. **接入客户端。** 展开「本机 MCP 接入」，按需点「复制 Codex 配置」或「复制 MCP 配置」。前者合并到 Codex 的 config.toml，后者合并到使用 JSON 的客户端。保留其他配置，重载客户端。目录移动后要更新 command 路径。

可以请 AI「搜索与工作流核验有关的技能，读取匹配版本，列出执行条件和需要留存的证据，暂不执行」。服务先用 notion_skill_search 按名称、说明和分组检索，再用 notion_skill_read 传入结果的 id 和 version 读取。正文只作参考，操作系统或业务账户的权限仍需独立确认。

### 同步和安全边界

- 使用 [Agent Skills API](https://developers.notion.com/guides/agent-skills/overview)。本版从 Notion 单向读取，通过 Windows 系统自带的 curl.exe 联网。不会上传文件、写入普通页面、执行技能文本、访问技能里的链接或运行附件。
- 本机连接和技能缓存由 Windows 当前账户的 DPAPI 加密保存在 %LOCALAPPDATA%\AgentOS-Studio\notion-v1。手动导出、复制的内容以及 AI 客户端已读取的副本由你另行管理。若客户端连接云模型，模型可能收到你开放的技能正文。
- 点击「增量同步」后，完整读取分组列表，仅下载版本变化的技能包。全部成功后替换本机缓存。变化的正文需要重新授权。删除或取消共享的条目在下一次成功同步时移除。暂时断网或部分下载失败会保留上次完整缓存，离线时无法立即感知云端撤权。
- Notion API 明确返回 401 或 403 时，已存连接会暂停 MCP 读取并清除授权。恢复连接后重新同步和授权。要立即停止某项读取，点「关闭 MCP 读取」。要清理整台设备上当前用户的令牌和缓存，点「断开并清除缓存」。这不会修改 Notion 的内容。
- 当前只解析含 name 和 description 信息头的 UTF-8 SKILL.md。单个正文上限 128 KiB，单个压缩包 8 MiB，解压上限 32 MiB。每个分组最多 100 项，本机最多 200 组、4096 项及 12 MiB 正文。超限或遇到不支持的归档格式会保留原缓存。
- 有连接却没有技能时，请核对目标工作区、技能库分享范围和 Read content 权限。测试连接成功不等于有权读取所有文件。若服务变更下载地址，程序会拒绝未经核对的地址。


## 了解一个系统

打开「系统发现」里的「接口清单」。导入有权使用的 OpenAPI 3 或 Swagger 2 JSON 文件、粘贴 JSON 文本，或输入公开的接口文档地址。输入网址会发起读取请求，只向你指定的文档地址取数据。已有登录态、密钥、Cookie 请留在原系统里。内部系统可先从其官方工具导出脱敏 JSON。普通网页地址、YAML、需要登录的链接不能直接解析。

先看操作名称、方法、路径、参数、权限声明及可能的影响。筛选到目标后再查看详情。说明由目标系统提供，可能过时或包含误导内容。工具只展示声明，无法确认当前账号真有权限，也不会执行文档里列出的业务动作。导出的能力清单可能含内部接口信息，分享前请检查。

## 把工具接给 AI

在「系统发现」的「MCP 工具」里选择一个工具，先测试连接，再复制配置。把对应的服务项合并到所用 AI 客户端的 MCP 配置里，保留已有服务。复制的是使用当前解压路径的 JSON，客户端使用 TOML 时请按原客户端的格式填写 command 和 args。移动目录或升级后请重新核对路径。

- 接口发现工具提供 discover_openapi 和 describe_operation。传入脱敏 JSON 字符串即可读取声明和单个操作，不联网执行。
- 目录查询、库存查询、Clash 状态和 Windows 信号各自有独立的使用条件。连接测试仅验证本机程序及协议，无法证明外部网站可达、业务数据完整或能读取聊天记录。
- Gitea 业务核验需要 Git、安装到标准目录的 Node.js 24 和足够的磁盘空间。首次可能联网下载指定版本的 Gitea 并验证摘要。它会启动隔离的回环实例，用合成数据测试操作发现、权限拒绝、写入和 SQLite 只读核验。遇到结果未知的写入不会自动重试。不要把实验目录、配置或数据库分享给别人。
- 原有看板、Mall 和环境检查继续依赖各自已有的运行环境。安装客户端不会自动部署这些系统。

## 检查新版

在「版本更新」里点「检查更新」。客户端内检查正式版使用 Windows 标准目录中的 GitHub CLI。也可以从[发布页](https://github.com/Judy-Github2003/AgentOS/releases)直接下载公开的 Windows 包。只有确认安装才会下载。校验依据是 GitHub 返回的 ZIP 摘要和包内的逐文件清单。它们用于检查文件一致性，不能替代发布者数字签名。

更新器只接受更高的正式版本，在本机应用数据目录中单独存放。新版验证通过后会打开一个新窗口，原窗口由你自行关闭。通过更新器安装过新版后，可启动已校验的上一版。手动解压的历史版本请从原目录启动。切换程序不会回滚业务数据或客户配置。
