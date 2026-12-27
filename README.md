<h1 align="center">
  <img src="docs/media/agentos.png" width="42" height="42" alt="" align="absmiddle">
  AgentOS
</h1>

<p align="center">
  <strong>让 AI 先看懂软件能做什么，再执行操作、核对结果。</strong>
</p>

<p align="center">
  <a href="docs/studio-031.md">Windows 0.5.4 使用手册</a>
  &nbsp; · &nbsp; <a href="lab/fedora055/README.md">Fedora 无障碍启动</a>
  &nbsp; · &nbsp; <a href="docs/build.md">从源码构建</a>
  &nbsp; · &nbsp; <a href="https://github.com/Judy-Github2003/AgentOS/releases">全部下载</a>
</p>

AgentOS 把 Windows 控件、网页操作和业务接口接到 Codex 等支持 MCP 的 AI 客户端。AI 可以先查看可用操作、必填字段和读写影响，再调用工具。提交后若没有收到回执，AgentOS 会保留 `UNKNOWN`，方便你独立核对，避免重复写入。

**Windows x64 预览版 0.5.4**　[下载完整程序（87.8 MiB）](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-MCP-Console-0.5.4.zip) · [SHA-256](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-MCP-Console-0.5.4.zip.sha256) · [发布说明](https://github.com/Judy-Github2003/AgentOS/releases/tag/agentos-v0.5.4-preview.1)

**Fedora 可选入口**　[只下载 Codex 启动脚本](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-Fedora-Codex-Launcher.tar.gz) · [SHA-256](https://github.com/Judy-Github2003/AgentOS/releases/download/agentos-v0.5.4-preview.1/AgentOS-Fedora-Codex-Launcher.tar.gz.sha256) · [安装步骤](lab/fedora055/README.md)。这两个脚本不包含 ChatGPT 客户端或 Fedora 工作空间服务。

| 我想做什么 | 从哪里开始 |
| --- | --- |
| 先试一次，不接真实系统 | 用「系统发现 → 接口清单」打开 [库存接口文档](docs/inventory.openapi.json)，查看查询与新增需要哪些参数。 |
| 让 AI 操作 Windows 软件 | 进入[桌面助手](docs/studio-031.md#桌面助手)，连接指定窗口，先读取标签或输入框。 |
| 把测试网站的操作变成 MCP 工具 | 有 OpenAPI 时[选择操作和字段](docs/studio-031.md#把业务接口交给-ai)。缺少文档时可从[授权的浏览器操作](lab/observed050/README.md)中生成工具。 |
| 给 AI 一个独立的 Linux 工作区 | 在「远程设备」接入 [Fedora 节点](lab/fedora040/README.md)，分配临时桌面或浏览器。 |
| 在 Fedora 尝试无截图的控件读取 | 安装可选的 [Codex · AgentOS 无障碍](lab/fedora055/README.md) 启动入口。已测登录页和独立 GTK 窗口，登录后聊天收发尚未验证。 |

## 第一次试用

下载上方的 Windows ZIP 和同名校验文件。在下载目录打开 PowerShell，执行以下命令。如果返回 `True`，将完整 ZIP 解压到新目录，双击 `AgentOS-Studio.exe`。预览包未做 Windows 数字签名，请保留 EXE 旁的 DLL 和子目录。

```powershell
$zip = 'AgentOS-MCP-Console-0.5.4.zip'
(Get-FileHash $zip -Algorithm SHA256).Hash -eq ((Get-Content "$zip.sha256" -Raw) -split '\s+')[0]
```

### 先看看 AI 能读到什么

1. 在 Chrome 打开两个普通网页，保持窗口可见。
2. 双击 `AgentOS-Studio.exe`，进入 **桌面助手**，选择 Chrome 窗口并连接。
3. 在控件列表选一个标签，点 **指给我看**。蓝框会标出它的位置。这个步骤不需要模型、账号或 API 密钥。

![AgentOS 桌面助手，在库存窗口中选中「入库记录」并显示可用操作](docs/media/desktop-assistant.png)

*截图来自 0.3.7 的合成库存窗口，展示了按名称识别控件的方式。*

### 让 Codex 动手

已安装 Codex CLI 的用户，在解压目录打开 PowerShell，运行下面这行命令。此后可直接从 Codex 调用，无需始终开着控制台。

```powershell
codex mcp add agentos-desktop -- (Resolve-Path .\AgentOS-Studio.exe).Path --desktop-agent-mcp
```

新建一个 Codex 对话，发出第一条指令。

> 用 agentos-desktop 查看 Chrome，列出可见的标签页，告诉我当前选中了哪个。先不要切换。

从结果里挑一个完整标题，让它切换并读回选中状态。

**自动选窗模式允许客户端自行选择窗口和执行操作**。若只想开放一个手选窗口，请改用[手选模式](docs/studio-031.md#桌面助手)。移除接入可运行 `codex mcp remove agentos-desktop` 并关闭已有会话。

## 陌生系统有接口文档，也能直接读

把 OpenAPI 或 Swagger JSON 导入 **系统发现**，就能查看可用操作、必填字段、认证方式和可能的影响。将下面的地址粘贴到 **系统发现 → 接口清单**，点 **读取地址**。也可以[打开 JSON 文件](docs/inventory.openapi.json)，保存到本地后用 **选择文件** 导入。

```text
https://raw.githubusercontent.com/Judy-Github2003/AgentOS/main/docs/inventory.openapi.json
```

同一个 `/inventory` 地址有两种用途。展开 `GET` 能看到可选的查询条数 `limit`，展开 `POST` 能看到新增库存需要商品编码 `sku` 和数量 `quantity`。AgentOS 只解析文档，不会向库存系统发请求。实际权限仍取决于业务账号。

<details>
<summary><strong>查看系统发现界面</strong></summary>

![系统发现展示合成库存接口，区分读取和可能写入的操作](docs/media/system-discovery.png)

</details>

## 提交后没有回应，怎么办？

在一次隔离测试中，表单已经记录了提交，界面却没有显示回执。AgentOS 返回 `UNKNOWN`。再次发送**同一操作号、同一内容**的请求，只会取回原结果。此时应先查业务记录，换新操作号可能造成重复提交。

| 已验证的任务 | 独立检查结果 |
| --- | --- |
| 在 Chrome 按标题切换标签 | 两轮共 12 次，窗口标题和选中状态全部一致 |
| 用 Codex 工具服务填写、勾选、提交 | 重放同一个请求，测试程序的账本仍只有一次提交 |
| 重新打开应用，复用已验证的流程 | 重新定位控件，用新参数执行，账本与预期一致 |

测试使用隔离环境和合成数据，覆盖工具执行与结果核对。模型自主规划、企业生产系统和自绘软件需要单独验证。[查看测试方法与原始回执摘录](docs/verification-037.md)

## 0.5.4 · 发现、执行与独立核验

在「系统发现 → 发现与核验」打开页面关系图，查看哪些操作确实触发过。打开联合核验记录，查看每笔操作的实际回执、独立读回及差异。AI 客户端可以用 `evidence.review` 查看相同的结果。

- **网页**　从本机测试入口和创建目录的意图出发，识别登录框、创建按钮和输入框，生成提交与核验两个 MCP 工具。实测 [File Browser 单字段创建](lab/discovery054/README.md)。
- **接口**　从成功请求中挑选动作与字段后，由 Rust 编译出 API 工具包。在 Homebox 成功登记并查回，实际调用不需要浏览器。
- **桌面**　[Windows 交接单](lab/native054/README.md)在窗口关闭后收到未知结果，使用独立文件核对。原始状态保留，不重放操作。
- **系统事件**　[独立 Fedora 日历服务](lab/fedora054/README.md)与 [WSL 文件实验](lab/fedora054/wsl/README.md)分开验证。系统活动只提供线索。

[上手与验收](docs/verification-054.md) · [构建指南](docs/build.md) · [客户端手册](docs/studio-031.md)

## 0.5.0 · 从陌生网页生成 MCP 工具

没有接口说明时，AI 可以在隔离账号里读页面、查出必填项、试办一次业务，再将成功步骤编译成能重复调用的工具。Studio 的「系统发现 → 业务工具包」支持预览和复制 MCP 配置。观察与编译由随包的 AgentOS-Business.exe 完成。

这次使用本地 Homebox 验证，得到查找、查数量、登记和盘点四个工具。换一件从未演练的物品，MCP 登记 3 盏，盘点改为 5 盏，独立数据库确认只有一条同名记录。全程没有截图、OCR 或坐标点击。页面整表单保存会把六个空字段从 NULL 改为空串，使用前请看核验范围。

当前只接本机隔离站点，AI 要参与挑选步骤。生成后仍依赖目标页面。下面的 0.4.6 文档接口路径可以继续使用。

[生成自己的工具包](lab/observed050/README.md) · [验收证据与限制](docs/verification-050.md) · [构建指南](docs/build.md)

## 0.4.6 · 把选定的业务接口变成 MCP 工具

在「系统发现」导入 OpenAPI 文档，勾选操作和字段，保存业务工具包，再将固定到文件摘要的配置复制给 AI 客户端。支持本机隔离实例和已连接的本地隧道。写入先预览，丢失应答时不自动重试。

已在 Vikunja 完成两轮任务创建与分派，在 Gotify 发布并核对唯一一条合成消息。Fedora 浏览器可按已认可的别名重新识别字段，遇到同名歧义会停止。测试使用的业务映射仍需选择，尚未做到只给一个网址就能独立接管陌生系统。

[开始使用](docs/studio-031.md) · [0.4.3 至 0.4.6 实测与限制](docs/verification-046.md) · [编译与复验](docs/build.md)

## 0.4.2 · 浏览器工作空间

Windows 客户端通过已有工作空间入口，在 Fedora 启动临时 Chromium。AI 可以观察控件、填写表单、选择选项、触发动作，再读回结果。每次连接独立分配会话，默认不复用个人浏览器登录。

[浏览器操作指南](docs/studio-031.md#用浏览器工作空间操作网站) · [实测与边界](docs/verification-042.md)

### 多 Agent 工作空间

在「远程设备」里选一个 Fedora 节点，展开「工作空间」，将启动配置交给不同的 AI 客户端。每个客户端只能管理自己连接创建的空间。同一节点安装目录最多同时保留 4 个受管空间。可以分别操作两份临时文档、计算数值、解析接口描述。断开前先把结果读回，临时文档不会保存。

[工作空间使用说明](docs/studio-031.md#多个-agent-怎样同时工作) · [实际测试与边界](docs/verification-041.md)

Windows 控制台可以添加多台 Linux 设备，通过 SSH 启动远端 MCP。已实测从接口文档发现操作清单，把清单写入 Fedora 私有桌面的 GNOME 文本编辑器并读回，另一个会话同时操作计算器。两个桌面各自退出，不占用正在使用的桌面。

[远程设备使用方法](docs/studio-031.md#连接-fedora-设备) · [Fedora 节点部署](lab/fedora040/README.md) · [跨机验收及边界](docs/verification-040.md)

## 继续了解

- [桌面 MCP 的 23 个工具](lab/desktop034/README.md) · 单次最多编排 8 步，支持等待、暂停和结果核验。
- [Notion 技能库](docs/studio-031.md#让-ai-复用一份经过核对的操作说明) · 让 AI 检索团队已确认的操作说明，按版本开放读取。
- [Windows 自动化](docs/studio-031.md#windows-自动化) · 搜索 Power Automate Desktop 的动作，校验已有流程。
- [开发指南](docs/build.md) · Rust、Tauri、React 工程目录、构建步骤及第三方声明。
