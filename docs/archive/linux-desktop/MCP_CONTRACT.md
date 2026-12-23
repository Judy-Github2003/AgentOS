# AgentOS-P0 MCP 接口契约

当前实现契约为 `agentos.p0.v1` 契约。下列名称、字段、阈值和测试步骤是本机 WSL2 原型的接口约定。实测结果见 [P0_ACCEPTANCE.md](P0_ACCEPTANCE.md)。部署及进程边界见 [ARCHITECTURE.md](ARCHITECTURE.md)。

## 传输和通用规则

- 单机 `stdio`，由真实 MCP 客户端在 Fedora 环境中启动服务进程。`stdout` 专用于 MCP 消息，诊断日志写到 `stderr`。以官方 Python SDK 的实际安装版本迭代并记录依赖锁定值。工具名固定，`tools/list` 公布参数和结构化输出的 JSON Schema。 [MCP 工具规范](https://modelcontextprotocol.io/specification/2026-07-28/server/tools) · [MCP Python SDK](https://py.sdk.modelcontextprotocol.io/)
- 每个请求均携带必填的 `instance_id`。服务进程启动时绑定一个已就绪的实例，核对 ID 后才读取或操作。`app_id`、`window_id`、`element_id`、`stream_id` 都是实例生命周期内使用的不透明字符串。控件移除后原 ID 失效，重新创建的控件获得新 ID。
- 成功时返回结构化字段 `instance_id`、`data`。截图附 MCP `image` 内容块。应用级失败返回 `isError: true`，结构化字段为 `instance_id` 和 `error`，后者含 `code`、`message` 及可选 `details`。JSON-RPC 方法、消息格式或协议参数错误使用协议层错误。实现同一输出 schema 时，应包含成功与应用错误形状。
- 工具拒绝未知字段，缺省值在 schema 中说明。错误详情仅包含恢复所需的实例证据。实例目录、凭据、环境变量、D-Bus 地址等信息由受控运行时管理。
- 指标使用虚拟显示的整型像素，坐标原点在左上角，矩形格式为 `{x,y,width,height}`，边界为左闭右开。X 窗口移动或控件重排后可重新读取位置。未得到可靠位置时返回显式错误，直接语义操作继续使用当前有效控件 ID。 [GNOME 控件几何文档](https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/method.Component.get_extents.html)

## 工具

表中省略每项都需要的 `instance_id`。除注明可选或有默认值的字段外，输入均为必填。

| 工具 | 输入 | `data` 内容和行为 | 常见应用级错误 |
| --- | --- | --- | --- |
| `system.info` | 无 | `contract_version`、`os_id`、`os_version`、`arch`、`kernel_release`、`backend`、`stream_id`、`display_width`、`display_height`、能力和限制 | `INSTANCE_NOT_READY` |
| `desktop.screenshot` | 无 | `mime_type=image/png`、`width`、`height`、`sha256`、`captured_at`，另附一块该实例的 PNG 图像。由客户端决定证据保存路径 | `CAPTURE_FAILED`、`INSTANCE_NOT_READY` |
| `window.list` | `include_hidden` 可选，默认 `false` | `windows[]` 含 `app_id`、`window_id`、`title`、`role`、`states`，存在时附 `rect`。发现范围限定为测试应用 | `BACKEND_UNAVAILABLE` |
| `element.tree` | `window_id`，`root_element_id` 可选，`max_depth` 默认 16、范围 1–32，`max_nodes` 默认 512、范围 1–2048 | `root`、`node_count`、`truncated`。节点含 ID、名称、角色、状态、能力和有序 `children[]`。达到限制时可从待展开分支重新读取 | `WINDOW_NOT_FOUND`、`ELEMENT_NOT_FOUND`、`OUT_OF_SCOPE` |
| `element.inspect` | 两种输入选一。直接查询用 `element_id`。按坐标查询用 `window_id` 和 `point={x,y}` | `element` 含应用和窗口 ID、名称、角色、状态、可用操作列表。支持时提供 `rect`、`text`、`value` 或选中项。按坐标使用 AT-SPI `Component` 命中并验证所属窗口 | `ELEMENT_NOT_FOUND`、`NO_HIT`、`OUT_OF_SCOPE`、`UNSUPPORTED_CAPABILITY` |
| `element.position` | `element_id` | `window_id`、`rect`、`coordinate_space=screen`，位置必须来自当前可见且呈现的 AT-SPI 控件 | `ELEMENT_NOT_FOUND`、`ELEMENT_NOT_VISIBLE`、`UNSUPPORTED_CAPABILITY` |
| `element.invoke` | `element_id`、`action_id` | `accepted`、`element_id`、`action_id`。动作 ID 从该控件的 `element.inspect` 获取，执行后按读回或事件确认业务状态 | `ELEMENT_NOT_FOUND`、`ACTION_NOT_FOUND`、`ACTION_FAILED` |
| `element.set_value` | `element_id`、`value`，P0 为最多 4096 个 Unicode 码点的字符串 | `before` 若可取得、`after`、`changed`。经 AT-SPI `EditableText` 替换全部文本并读取实际值。下拉选项和复选框通过发现到的语义动作管理 | `ELEMENT_NOT_FOUND`、`UNSUPPORTED_CAPABILITY`、`VALUE_NOT_APPLIED` |
| `input.click` | `window_id`、`x`、`y`，`button` 默认且仅支持 `left`，`click_count` 默认为 1，支持 1 或 2 | `sent`、`x`、`y`、`window_id`。验证该点在本实例与目标窗口内、落在许可应用范围内，再向虚拟显示发送输入 | `INVALID_ARGUMENT`、`WINDOW_NOT_FOUND`、`OUT_OF_SCOPE`、`ACTION_FAILED` |
| `input.type` | `window_id`、`text`，`expected_element_id` 可选 | `sent`、`characters`、`window_id`。确认窗口和可编辑控件焦点，再向虚拟显示输入。P0 坐标路径支持最多 1024 个可打印 ASCII 字符，Unicode 文本用 `element.set_value` | `INVALID_ARGUMENT`、`FOCUS_MISMATCH`、`OUT_OF_SCOPE`、`ACTION_FAILED` |
| `event.read` | `stream_id`、`after_seq`、`limit` 可选，默认 100、范围 1–500，`filter` 可选 | `events[]`、`oldest_seq`、`latest_seq`、`next_after_seq`，读取当前可用事件 | `STREAM_RESET`、`EVENT_GAP`、`INVALID_ARGUMENT` |
| `event.wait` | `stream_id`、`after_seq`、`timeout_ms`，范围 0–30 000，`filter` 可选 | `event`、`timed_out`、`oldest_seq`、`latest_seq`、`next_after_seq`。若已有匹配事件则立即返回，超时为成功结果且 `event=null` | `STREAM_RESET`、`EVENT_GAP`、`INVALID_ARGUMENT` |

`OUT_OF_SCOPE` 表示调用目标超出受控显示、实例或应用范围。后端中途失联时明确报告失败。语义动作和坐标操作可产生副作用，调用方遇到超时应先读取实际状态，然后决定是否重试。

## 事件和游标

观察器在启动就绪前订阅 AT-SPI。每条实际接收且规范化后入池的事件，均分配从 1 开始严格递增的 `seq`。同一事件流用 `stream_id` 标识，观察器重启会更换该值。`timestamp` 采用 UTC RFC 3339，以 `seq` 为排序依据。

| 字段 | 含义 |
| --- | --- |
| `seq`、`timestamp` | 入池顺序及接收时间 |
| `app_id`、`window_id`、`element_id` | 当前实例内的事件归属。移除控件从监听缓存恢复其身份。后端缺少身份时保留字段并记 `null` |
| `type` | `text.changed`、`state.changed`、`element.added` 或 `element.removed` |
| `detail` | 可选。如状态名称、插入或删除文本的方向、父控件 ID、AT-SPI 子事件名 |
| `before`、`after` | 可取得时记录。缺失表示未取得，显式 `null` 表示已知状态无值 |
| `source` | P0 实测事件为 `at-spi` |

缓冲保留最近 2048 条事件，采用先入先出淘汰。`after_seq` 是排他游标，0 用于从流开头读取，或首次通过 `event.read` 读出 `latest_seq` 后仅等待新变化。仅检查服务已返回的 `next_after_seq` 覆盖的范围来推进游标。

- `event.read` 依序扫描保留的事件，可按 `type`、`app_id`、`window_id` 或 `element_id` 过滤。返回结果达到 `limit` 时，`next_after_seq` 是最后一个已扫描事件的序号。扫描耗尽时返回扫描上界，即这一轮开始读取时的 `latest_seq`。
- `event.wait` 遵循同一过滤规则，返回第一个匹配事件及该事件序号。等待通过监听器通知唤醒。超时时返回截至最后扫描位置的游标，客户端可接着等待。客户端断开或实例停止时取消等待。
- 若 `after_seq` 小于 `oldest_seq - 1`，返回 `EVENT_GAP` 和最早、最新序号。先重读当前控件状态，再从可用游标继续。不同 `stream_id` 返回 `STREAM_RESET`。调用方需重新读取系统信息和控件树，然后建立新游标。

## 真实客户端验收示例

由 `tests/` 下的独立脚本使用官方 Python SDK 启动实际服务进程、发现工具和发送调用。测试应保留协商的协议版本和安装的 SDK 版本。以下步骤是测试编排，实际响应见验收证据。

1. 启动一个独立测试桌面。由客户端启动本机 `stdio` 服务，用 `tools/list` 断言十二项完整可见。调用 `system.info` 获取实例和事件流信息，记录当时最新序号。
2. 通过 `window.list` 查找 GTK 样例窗口，通过 `element.tree` 读取完整树。按可访问名称查找文本框、按钮、复选框、下拉框、状态栏和弹窗触发控件。用 `element.position` 读出文本框位置，取边界内点调用 `element.inspect`，验证命中同一控件。
3. 用 `element.set_value` 写入合成文本，然后用 `element.inspect` 验证读回值。用 `element.invoke` 调用新增和删除按钮，重新读树确认变化。再验证复选状态、下拉框和弹窗。使用 `event.read`、`event.wait` 按序号核对文本、状态、新增和删除事件，验证过滤以及一次等待超时。
4. 在客户端暂停事件查询的时间段内触发至少一项操作，恢复后读取期间事件。独立记录语义流程的截图调用数、坐标操作数和模型轮询数。预期三者均为零。
5. 单独执行 `input.click`、`input.type` 和 `desktop.screenshot`。通过工具读回坐标输入的文本，验证 PNG 尺寸、签名和 SHA-256，并由客户端保存证据。启动第二个实例，断言其树和事件流未受到第一个实例的调用影响。
6. 关闭客户端及其创建的服务，停止测试拥有的桌面，核对进程和套接字均已回收。保存 MCP 调用及回复摘要、事件 JSONL、PNG、进程回收报告和退出码。测试产生的实测数据写入基准和验收报告。
