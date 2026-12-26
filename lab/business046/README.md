# AgentOS Business MCP

[Windows 操作说明](../../docs/studio-031.md) · [验证记录](../../docs/verification-046.md)

## 从本地观察记录启动工具

0.5.4 新增 explore、discover、promote、reconcile 和 evidence.review。操作说明与适用边界见[联合验收](../../docs/verification-054.md)。

0.5.0 新增 `observe` 和 `compile`，原有 `agentos.business.v1` 工具仍由 Rust 直接处理。以下命令使用发行目录中的 EXE。请在隔离的工作目录运行，换成自己测试实例的端口，输出文件须为新文件。

```powershell
$exe = Resolve-Path .\agentos-business.exe
& $exe observe --url http://127.0.0.1:18463/ --out .\trace.json
& $exe compile --trace .\trace.json --recipe .\recipe.json --out .\observed-pack.json
$digest = (Get-FileHash .\observed-pack.json -Algorithm SHA256).Hash.ToLowerInvariant()
& $exe serve --pack .\observed-pack.json --digest $digest --journal .\observed-ledger
```

只接受 `http://127.0.0.1` 上 1024 至 65535 的规范十进制端口。观察地址限站点根路径，工具包的 `origin` 不含末尾斜线。先核对观察记录、配方和生成的工具包，再固定文件摘要。请通过当前进程环境设置测试登录项 `AGENTOS_WEB_USER`、`AGENTOS_WEB_PASSWORD`，不要将其写入命令行。

新命令和 `agentos.observed.v1` 依赖系统安装的 Node.js。Windows 使用系统 Program Files 下的 `nodejs/node.exe`，其他平台使用 `/usr/bin/node`。启动前按 EXE 同目录的 `SHA256SUMS.txt` 核对 `labs/observed/observed.cjs` 及该目录所有依赖，拒绝链接、缺件和未列入清单的文件。清单使用 UTF-8，每行由 SHA-256、两个空格和以正斜线分隔的安装相对路径组成。请先从可信渠道核对发行包。清单与安装组件同时被替换时，仅靠本地清单无法鉴别发布者。

运行 `cargo test --release --locked -- --include-ignored` 可附带系统 Node.js 转发测试。测试仅使用合成脚本核对参数、标准输入输出和环境传递，不执行浏览器业务操作。

## 从接口文档生成工具

Studio 内置的编译器与本目录中的 Rust 程序共用 contract.rs。Studio 可以完成选择和预览。以下命令用于自动构建及回归。所有输入文件都应来自可信的本地测试目录。在暴露工具之前核对端口对应的程序和接口权限。

```powershell
cargo test --locked --release --manifest-path lab/business046/Cargo.toml
cargo build --locked --release --manifest-path lab/business046/Cargo.toml
$exe = Resolve-Path ./lab/business046/target/release/agentos-business.exe
& $exe catalog --spec ./spec.json
& $exe build --spec ./spec.json --select ./selection.json --origin http://127.0.0.1:18463 --out ./tools.json
$digest = (Get-FileHash ./tools.json -Algorithm SHA256).Hash.ToLowerInvariant()
& $exe serve --pack ./tools.json --digest $digest
```

selection.json 是 JSON 数组。每项含 id、name 和 fields。id 取自 catalog，name 是 MCP 工具名。fields 用 path_、query_、body_ 前缀选择要开放的字段。必填参数自动加入，可用 required 进一步收紧。可选 description 是给操作者的说明。需要认证但文档未声明时可设 auth 为 true，认证在进程启动时从 AGENTOS_BUSINESS_TOKEN 读入。默认采用 Swagger basePath，若文档使用 OpenAPI servers 或隧道另有前缀请显式传 --prefix。不能使用任意外部 URL、外部引用或任意请求头。

MCP stdio 只处理逐行 JSON-RPC。支持 initialize、ping、tools/list 和 tools/call。协议文档中的文本均视为不可信输入。写入工具默认预览。业务操作号 _operation 必须在当前本地日志目录和同一目标地址内唯一。保持预览参数不变并增加 _execute=true 才会提交。操作号记录由文件独占创建，在联网前持久化，写入只尝试一次。相同操作号与参数只能读回本地状态，参数变化返回 CONFLICT。请求前连接失败也会保守记为 UNKNOWN。预览不是审批凭证，程序没有强制外部人员事先审批。

## 接口迁移

```powershell
& $exe repair --spec ./updated.json --pack ./tools.json --out ./candidate.json
```

在相同系统标题下用相同方法、操作标识与摘要匹配，缺少稳定标识时要求摘要非空且唯一。核对已选输入、认证声明和请求体要求。修复命令只写新文件，不自动替换旧配置。对照 changes，重新预览，先用只读工具验证目标，确认后复制新配置。当前只针对路由移动，不能保证响应结构、未建模约束或实际业务影响不变。

## 复核入口

- scripts/ci029/select-vikunja.mjs 按已核对的业务描述选取 8 项能力，生成工具选择清单。
- scripts/ci029/Test-Vikunja.mjs 和 Test-Holdout.mjs 分别消费两种真实服务的合成测试账号，后者以冻结后的同一程序执行。
- scripts/ci029/Test-Repair.mjs 在独立回环代理上模拟路由变化和写入后丢响应。
- scripts/ci029/browser-probe.cjs 与 lab-login.cjs 仅供隔离测试。登录夹具只为新建的测试浏览器提供合成账户，不能装进日常节点。
- scripts/ci029/Audit-Vikunja.py 只读核对账本。scripts/ci029/Audit-046.mjs 对照已归档的 MCP 与业务结果。
