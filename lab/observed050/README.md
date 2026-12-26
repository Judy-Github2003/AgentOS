# 从网页操作生成 MCP 工具

0.5.0 的入口是 Windows 发行包里的 `AgentOS-Business.exe`。Rust 校验参数和配套组件，再启动本目录的观察引擎。Playwright 通过独立的无头 Chromium 实例读取页面语义。生成的工具仍会运行网站前端，网站自身负责业务请求。无需提供 OpenAPI。

## 准备

- 解压完整的 Windows 包。保留目录结构及 SHA256SUMS.txt，安装标准位置的 Node.js 22+ 和 Chrome 或 Edge。开发构建使用 Node.js 24。
- 使用授权、可复原、只有合成数据的本机测试实例。入口仅接受 `http://127.0.0.1:端口/`，端口范围为 1024 到 65535。测试站点、测试账号和业务数据库均不随程序分发。
- 由宿主向子进程注入 `AGENTOS_WEB_USER` 与 `AGENTOS_WEB_PASSWORD`。不要将凭据写到工具包、命令行或轨迹里。DOM、参数样本和回执可能含业务信息，保存前按业务范围审核。
- **观察时的页面操作会真实提交表单。** 此阶段应限制在隔离副本。只在生成工具后才有按工具预览、去重和匹配写请求的运行机制。

## 1. 观察

在解压目录启动进程，输出文件需为新路径。以下地址是本轮保留的本地端口。

```powershell
.\AgentOS-Business.exe observe --url http://127.0.0.1:50071/ --out .\observations.json
```

标准输入每行一条 JSON，读取每条响应的 `view` 后再决定下一步。以下是本次站点登录的实际操作。其他网站先辨认它的控件。

```jsonl
{"phase":"login","op":"home"}
{"op":"view"}
{"phase":"login","op":"fill","target":{"label":"Email"},"credential":"user"}
{"phase":"login","op":"fill","target":{"type":"password"},"credential":"password"}
{"phase":"login","op":"activate","target":{"role":"button","name":"Login"}}
{"phase":"login","op":"expect","target":{"role":"button","name":"Create"}}
```

业务阶段省略 `phase`。用 `activate` 选中语义控件，用 `fill` 填合成值，用 `expect` 确认状态，用 `read` 取得业务值。通过 `target.within` 指明限定区域。提交后再次查询，建立前后对照。结束时输入 `{"op":"finish"}`，等待 `closed=true`。只有操作记录进入编号序列，`view` 不占编号。执行了按钮动作不能证明业务成功。

## 2. 由观察记录选择可复用的步骤

本轮由 AI 分析页面、校验信息与请求元数据，给出 `recipe.json`。生成器不会自动理解任意网站的全部业务。验收包内的三个文件 `trace.json`、`recipe.json`、`inventory.mcp.json` 可对照阅读。

| 字段 | 选取方式 |
| --- | --- |
| title、login | 名称及可重放的登录步骤编号。此处选用第 6 到 10 步，排除注册。 |
| tools[].name、description、write | 给调用方的操作名、用途和业务写标记。写标记须与所选记录相符。 |
| indices | 按执行顺序组合观察过的成功步骤。可以重用查询步骤。不要选注册、试错或缺失校验的路径。 |
| bindings | 用 examples 中出现的完整字符串建立参数，对值和语义定位中的同名字段做一致替换。quantity 为 true 时只接受 1 到 999999 的正整数字符串。 |
| readChecks | 将工具内部从 0 开始的读值步骤编号映射到参数名。盘点第 9 步核对 previous，第 19 步核对 quantity。 |

在验收目录执行以下命令。编译基于轨迹和规则，无须重新登录。替换第一行的路径即可在其他解压位置使用。

```powershell
$exe = '..\AgentOS-MCP-Console-0.5.0\AgentOS-Business.exe'
& $exe compile --trace .\trace.json --recipe .\recipe.json --out .\rebuilt.json
(Get-FileHash .\rebuilt.json).Hash -eq (Get-FileHash .\inventory.mcp.json).Hash
```

## 3. 接入 AI 客户端

Studio → 系统发现 → 业务工具包，选择生成的 JSON，核对来源、参数和影响，再复制 MCP 配置。也可将下面的进程作为 stdio 服务器启动。调用端需要使用同一持久化目录保存同一站点的操作记录，区分账号与环境。摘要需先与可信交付清单核对。

```powershell
& $exe serve --pack .\inventory.mcp.json --digest 65d718b30ae103d1c76018b080dd6e669bf619c33f26e8361c9ef89056678193 --journal .\journal
```

调用 `tools/list` 查参数。以下是两次 `tools/call` 的 params，第二条只预览。预览按工具包静态展示影响，不访问网站，不能证明当前库存和权限。

```jsonl
{"name":"inventory.inspect","arguments":{"item":"云帆信号灯 02FE3393"}}
{"name":"inventory.recount","arguments":{"item":"云帆信号灯 02FE3393","previous":"5","quantity":"6","_operation":"local-check-001"}}
```

- 写入必须带 `_operation`。明确提交时才增加布尔值 `_execute=true`。运行时通过方法、路径形态、阶段和可见字段名限制已观察的写请求。此判断不验证每一个请求值，也不能保证服务端行为不变。
- `sent` 描述业务写请求。只读查询也会重新登录，登录可能同步账号偏好。整表单保存可能修改未编辑字段。
- `ACK` 需要结合 `duplicate`、`reads` 和独立回读解释。同号重放可能只取回历史结果。`CONFLICT` 表示同号异参。`REJECTED` 或 `INVALID` 时核对前置状态和参数。`UNKNOWN` 需核对服务端或独立账本，禁止盲目改号重试。去重不能跨丢失的本地记录目录，检查旧值也不构成数据库原子锁。
- 工作流依赖实际控件文案、语言、登录和结果布局。出现页面变化请重新观察。本轮未覆盖多因素、第三方单点登录、跨域子页面、WebSocket 业务或并发编辑。

## 4. 回归

```powershell
node --test lab/observed050/test-observed.cjs
node scripts/ci029/Audit-050.mjs '你解压的验收目录'
```

第二条只检查存档一致性，不会启动站点。完整结论见[验收报告](../../docs/verification-050.md)。
