# AgentOS 0.5.0 · 没有接口文档的库存系统实测

**结论**　AI 从空白本机实例的网页识别流程并编写步骤选择规则。生成器编译出 4 个 MCP 工具。换用探索阶段从未出现的名称，工具成功登记、盘点并查回，数据库独立确认是同一条记录。这个结果覆盖一次真实网站的库存工作流。自动理解任意网址、自动判断全部权限、无浏览器直调 API 都还没有得到验证。

## 盲测怎么做

- 独立准备方从 [Homebox v0.27.1 官方发行页](https://github.com/sysadminsmedia/homebox/releases/tag/v0.27.1) 下载 Windows x64 包，核对发布摘要、checksums.txt 与程序摘要。准备时只看安装相关信息。账号、物品起始均为空。站点使用独立数据目录和 SQLite，只监听本机回环地址。
- 探索方得到站点根网址、合成账号信息、需先注册的提示和库存任务。没有提供业务路由、接口文档、源码、SDK、数据库结构、控件定位或答案。通过正常网页先注册再登录。选择站内已有的 Office 作为存放位置。独立核验方在相应写入后才给出业务快照。
- 使用 AgentOS 的无头浏览器读页面结构，按角色、名称、标签和上下文操作。观察记录包含 47 步，登录与注册相关 10 步，业务 37 步。共 18 次控件激活、12 次填值、9 次状态检查、6 次读值和 2 次打开首页，另有未编号的页面查看。业务探索、调用与核验均未用截图、OCR、坐标点击或人工操作桌面。确实使用了浏览器语义控件操作。独立核验使用只读数据，不依赖浏览器回显。
- 用户没有演示业务。AI 根据页面与请求反馈，选取已观察步骤并在 recipe.json 中描述入参、写入属性与回读条件。生成器校验记录并导出 agentos.observed.v1 工具包。后续执行按工具包运行，无须模型逐步选控件。未度量模型开销。
- 网页先提示 “Please select a location.”。第 15 步的 Create 按钮被激活，但没有发出业务请求。第 16 至 18 步选择位置再提交才出现创建请求。这个失败促使 location 成为登记工具的必填参数。登录和偏好同步单列，业务创建与保存分别观察到 POST /api/v1/entities 和 PUT /api/v1/entities/:id。请求由网页发起。没有把这些路径预先写到探索规则中。

## 实际交付的工具

| 工具 | 参数 | 执行依据 |
| --- | --- | --- |
| inventory.find | item | 在当前搜索结果页统计同名项，不保证全库计数 |
| inventory.inspect | item | 结果只有一条且名称匹配才读数量 |
| inventory.register | item、location、quantity | 先查无结果，提交到已存在的位置，再搜索同名记录和数量 |
| inventory.recount | item、previous、quantity | 验证唯一结果、旧数量和编辑框，保存后重新查数量 |

数量按十进制字符串提供。写入须带业务操作号 `_operation`，默认仅预览。预览不登录，不检查实时权限和库存。显式 `_execute=true` 才进入执行。登录可能触发个人偏好 PUT，查询的 sent=false 仅指没有业务写入。仅验证了新建账号在自身空间具有本次操作权限，未验证其他角色。

## 可核验的结果

| 阶段 | 实测结果 | 验收目录中的证据 |
| --- | --- | --- |
| 演练 | AOS-TRAIN-050 从 7 改到 9，正式盘点时保持 9 | trace.json、recipe.json、independent/result.json |
| 首次查询 | 偏好同步延后，运行时在错误阶段阻止请求，未业务写入。修复登录稳定等待后再查为空 | 01-lookup、02-lookup |
| 正式登记 | 云帆信号灯 02FE3393 未出现在轨迹、规则或工具包中。预览后登记 3 盏，HTTP 201 | 03-preview、04-register |
| 重复与冲突 | 同号同参取历史结果，同号异参 CONFLICT，均未再次提交 | 05-duplicate、06-conflict |
| 数量不符 | 实有 3，给出旧值 4。步骤 5 找不到对应数量控件，REJECTED / NOT_FOUND。没有进入保存 | 07-wrong-previous |
| 正式盘点 | 预览后 3 改到 5，HTTP 200。新 MCP 进程再次读出唯一同名项和 5 盏 | 08-preflight、09-recount、10-inspect |
| 其他保护 | 重复盘点未提交，新号重复登记被拒绝，数量 0 无效 | 11-repeated-edit、12-already-exists、13-bad-input |
| 非空资料对照 | 另一件物品 11 改到 13。预填序列号、型号、厂商、购买来源、售予对象 5 项逐值相等 | preservation-trace.json、14-preserve-preview、15-preserve-write、independent/05-preserve.json |
| 独立停服核验 | 11 行保留，SQLite quick_check 为 ok，3 件物品分别是 9、5、13 | independent/stopped.json |
| 正式包及重启 | 用正式包重新编译得到完全相同的工具包，错误摘要拒绝。随后两次重新启动站点并通过 MCP 各查到唯一的 5 盏，启动的进程均已关停 | packaged/checks.json、packaged/regenerated.json、packaged/restart.jsonl、packaged/launcher.jsonl |

**整表单的实际影响**　正式盘点前后，记录 ID 同为 `ded480ae-ab8c-4c96-b9ff-c3f1f5fe2008`，同名数量均为一条，其他物品行变化为 0。比较目标行 29 列，除了 quantity 和 updated_at，另有 notes、serial_number、warranty_details、purchase_from、sold_to、sold_notes 从 NULL 变成空字符串。另一次非空对照中只有数量和更新时间变化。两次结果均保留。实测之后已在工具描述与预览中加入整表单提示，正式包复验了该提示。没有证明所有非空字段或并发编辑都能保留。

## 交付检查

- 业务 Rust 进程测试共 12 项通过，含单独执行的系统 Node.js 分发测试。网页观察引擎 9 项和既有语义浏览器 17 项通过。操作号已占用但结果丢失的 UNKNOWN 用本地中断账本测试，不计为真实站点断网试验。
- Studio 常规 Rust 测试 64 项通过，3 项默认忽略。其中正式 ZIP 升级测试另行通过，专用 Debian 安装和 Kanboard 环境检查 2 项未跑。7 组界面测试使用模拟 IPC，业务工具进程、打包检查和数据库核验使用实物。额外的 NTFS 目录联接手工试验被执行策略拒绝，未把它记为通过。
- Windows Release 构建与包校验通过。清单覆盖 1469 个文件。独立 TypeScript 类型检查仍有与 0.4.6 基线一致的 13 条诊断，涉及原有桌面、工具包、远程与工具中心代码。构建成功不代表严格类型检查全绿。
- 工具包 SHA-256 为 `65d718b30ae103d1c76018b080dd6e669bf619c33f26e8361c9ef89056678193`。观察轨迹 SHA-256 为 `2524566d8f36e7eead627cfafca42766d97e0de8af51a52d0dcf534adefd5a21`。
- 对照验证脚本为 `node scripts/ci029/Audit-050.mjs <验收目录>`。脚本核对原始回执、两次回读、未见过的名称、首次失败、重复抑制、编译一致性与独立快照，不能替代重跑网站。验收目录仅保留合成数据、脱敏记录与构建日志，不含账号文件、原始浏览器配置或数据库。

## 使用边界

当前为本地未签名开发版，未发布。Studio 可预览和复制 MCP 配置。观察和编译入口在配套进程，详见[操作说明](../lab/observed050/README.md)。调用需保留整个安装目录、Node.js 和标准位置的 Chromium 浏览器。只支持本机隔离站点入口。页面语言、登录过程、控件名称或前端行为变化时可能需要重新观察。

同一站点和操作号共享本地持久化记录。结果为 UNKNOWN 时先独立查账，不自动重做写入。没有跨机器去重或数据库原子并发保证。该实验未使用生产业务、真实 IPM 账号或日常桌面会话，未修改 Fedora 节点。
