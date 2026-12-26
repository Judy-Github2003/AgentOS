# 0.5.4 · 网页探索与工具生成

在独立的本机副本中，用合成账号试办单字段创建流程。此版本面向 Windows，依赖完整 AgentOS 包、标准位置的 Node.js 22+ 和 Chrome 或 Edge。根据已授权的创建意图选择页面按钮，推断登录字段、弹窗新增字段、提交按钮和结果。没有业务路由表或目标站点 SDK。仍然依赖目标网页和按钮名称。

## 在专用测试站点使用

通过受控进程环境向 AgentOS 注入 `AGENTOS_WEB_USER` 和 `AGENTOS_WEB_PASSWORD`。只接受本机回环 HTTP 根地址且端口不低于 1024。示例端口对应本次已停服的独立实例。请指定自己可回滚的测试站点和全新输出目录，避免给项目生产账号配置此命令。

```powershell
$exe = '.\AgentOS-Business.exe'
& $exe explore --url http://127.0.0.1:50612/ --kind folder --name 试办甲054 --out .\review
```

**预览真实登录**，只检查目标入口和同名项是否存在。登录可能同步个人设置。未加 `--allow-create` 时不激活创建入口。当前输入支持 2 至 60 个字母、数字、汉字、下划线或减号。当前只验证过 folder。另有 project 和 list 的中英文候选规则，尚未在真实项目管理系统验证。

明确允许在隔离站点真实创建一条演练数据后，再运行下一条命令。

```powershell
& $exe explore --url http://127.0.0.1:50612/ --kind folder --name 试办甲054 --out .\training --allow-create
```

生成的 `workflow.mcp.json` 包含 `workflow.submit` 和 `workflow.verify`。在 Studio 的业务工具包中选择该 JSON，核对影响和工具摘要后再接入。第一个工具要求参数 `field1`、`_operation`。默认 MCP 预览仅做静态检查。实际执行同一操作号须显式传入 `_execute=true`。第二个工具只需 `field1`，会重新登录再查结果。仅用合成、唯一、无斜线的短名称。该测试站点的目录请求在路径中携带名称，原有观察器会隐藏编码路径段；新名称必须符合已观察的路径形态。此处验证了不同中文名称，不保证纯英文名称匹配同一请求。检查账号授权和目标业务范围仍由调用方负责。

若结果为 UNKNOWN，先查目标文件或独立账本，不要自动重试写入。观察阶段本身会写业务数据，编译失败不代表没有创建。登录时序、页面变化和站点自发请求也可能导致拒绝。

## 从现有记录生成图

```powershell
& $exe discover --trace .\training\trace.json --views .\training\views.json --out .\graph-copy.json --recipe .\recipe-copy.json
& $exe compile --trace .\training\trace.json --recipe .\recipe-copy.json --out .\copy.mcp.json
```

- `--views` 可省略。给出时，输入是带 index 与 view.tree 的数组，逐步核对 SHA-256。只提供 trace 时仅按原始页面摘要识别状态，无法补出未记录的可见控件。
- 图的节点是可见控件形态，边是观测到的动作。候选列表分状态计数，同一按钮可能在多个状态出现。只有按状态、角色及完整名称唯一关联过的激活标为 observed。候选和 HTTP 成功都不能证明当前用户权限或业务最终成功。
- `--recipe` 可省略，省略时复杂轨迹也可出图。自动生成仅处理一段登录和一段连续无失败的业务。创建要求一次业务写、有同名缺失检查、有绑定输入并精确读回结果。多次写请求、额外续期、删除或注册、拒绝状态、缺失读回等情况转为人工分析。需要人工选择步骤时，仍可按 [0.5.0 操作说明](../observed050/README.md) 编写规则。
- 页面标题、流程输入、目录名、操作回执等可能含业务信息，输出只适合受控环境。测试包已检查合成账号及口令未进入证据。图中字段和候选均不能证明完整权限或参数规范。本轮验证的是一种创建流程，未测上传、删除、覆盖、并发、跨域、第三方登录等。

## 测试

```powershell
node --test lab/discovery054/graph.test.cjs lab/discovery054/explore.test.mjs
node lab/discovery054/audit.mjs '验收目录\web'
```

离线审计核对四轮独立物品、生成结果、MCP 调用和文件系统对照。最后一轮 `web/final` 同时覆盖新版 Rust 入口和三个脚本。前一轮 `web/auto` 是独立的源码入口，`web/release` 是主程序先实现 discover 时的阶段版，根目录记录最初的配套试验。只将最后一轮计为本次正式业务。