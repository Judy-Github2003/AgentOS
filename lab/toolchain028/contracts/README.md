# 本地 Kanboard 任务预览验证

`openapi.json` 描述本轮 Rust 适配器的 `POST /preview`，只使用合成输入。它给出拟创建一项任务的影响、目标项目、所需项目成员身份和预览不写入的承诺。项目成员身份是否有效、创建是否成功或账本是否一致，均需通过实际业务流程另行核验。这个接口由实验人员预先指定，未测试自动发现。

## 本轮结果

完整记录在 [evidence-gateway.json](evidence-gateway.json)，六个工具的版本、本机路径和验证结果见 [tools-gateway.json](tools-gateway.json)。[evidence.json](evidence.json) 和 [tools.json](tools.json) 保留前一轮仅连接 Prism 的结果。记录表示执行当时的状态。模拟服务在验证后关闭。

| 工具 | 通过的测试 | 可以排除的误判 |
| --- | --- | --- |
| Spectral | 基线无告警。删除操作名后检出 `operation-operationId` | 只有路由的描述也能直接生成稳定工具名 |
| oasdiff | 同版本无告警。增加必填 `approver` 后返回 `new-required-request-property` | 增加字段对既有调用一定兼容 |
| quicktype | 对合成成功回执生成 Rust 类型，参与实际编译及两端的回执反序列化 | 只看样本就认定客户端能消费返回值 |
| Progenitor | 从 OpenAPI 生成客户端，编译并分别调用两端的 `preview_task` | 命令行存在就能生成可调用的客户端 |
| Prism | 在临时回环端口提供模拟服务，对有效请求和缺少标题的请求分别返回 200 和 422 | 只有真实后端就绪以后才能先验证输入和断言 |
| Hurl | 两端的 200 回执七个业务字段和 422 错误字段均通过断言 | 服务可连通就等于返回语义正确 |

Prism 使用固定示例。网关额外收到 `contract-028-alt` 和不同标题，实测两项均随输入变化。两端总计七次 HTTP 预览，其中 Hurl 四次、生成客户端两次、额外回显检查一次。Hurl 关闭重试。仅对预览有效，本目录没有写入或自动重试写入的代码。整个验证脚本未使用截图、OCR、坐标、模拟输入、页面控件或人工判断。

## 复验

使用 Windows PowerShell 7.3 以上的独立进程、Node、npm 和已有 AgentOS-Studio-Build 稳定版 Rust gnullvm 工具链。在本目录运行，工具及编译缓存全部放在 `%LOCALAPPDATA%\AgentOS-Discovery-Lab\integration-028\contracts`。已安装时跳过第一条。安装脚本使用上游发布文件和固定校验值，npm 通过锁文件安装并关闭依赖脚本。

```powershell
pwsh -NoProfile -File .\install.ps1
pwsh -NoProfile -File .\verify.ps1
pwsh -NoProfile -File .\verify.ps1 -Gateway -Compile
```

第三条要求项目的 `integration-028\bin\agentos-kanboard.exe` 正在监听 `127.0.0.1:18286`。脚本先核对监听进程路径。临时 Prism 由脚本创建和关闭，Rust 网关的生命周期由调用方负责。`-Compile` 从隔离的 Cargo 缓存离线构建客户端，并把 quicktype 类型和 `smoke.rs` 一起编入实验程序。脚本每次成功后覆盖对应轮次的 JSON 结果，复验前请保留需要对照的历史文件。

## 失败与限制

- 首次把发布元数据存为 `oasdiff.json`，命令误作配置读取并返回 107。元数据改名后，在全新临时目录复验通过。
- Hurl 8.1.0 的 `--no-jsonpath-coercion` 令标量路径返回列表，导致断言失败。恢复默认标量提取后复验通过。Spectral 的 JSON 输出使用 `--quiet` 去掉附加说明行。
- 网络下载曾超时。对照 cargo-progenitor 0.17.1 的 Cargo.lock 校验缓存文件后离线完成构建。Cargo 报告上游锁定的 `pin-project-lite 0.2.17` 以及 `serde`、`serde_core`、`serde_derive` 三个 `1.0.229` 版本已撤回。npm 也提示若干间接依赖已弃用。实验未做依赖安全审计，未打包工具、生成的 SDK、依赖或二进制供分发。
- Progenitor 要求两项 nightly 格式化设置，稳定版 rustfmt 首次报错退出。脚本用 `format-stable.rs` 仅对本次生成流程改调真实的稳定版 rustfmt，采用 Rust 2024 默认样式，省略文档与注释重排。生成器版本从隔离目录的 `.crates.toml` 读取，调用可用性通过 `cargo-progenitor.exe progenitor --help` 核验。
