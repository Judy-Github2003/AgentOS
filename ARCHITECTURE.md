# AgentOS-P0 架构

状态为设计提案。已实测的节点环境见 [ENVIRONMENT_BASELINE.md](ENVIRONMENT_BASELINE.md)，实现进展和验收证据见 [P0_ACCEPTANCE.md](P0_ACCEPTANCE.md)。以下流程需要在独立 Fedora 实例上实现并复测。资源占用、操作延迟和事件吞吐待实测。

## 目标和接手方式

AgentOS 为 AI 提供可观察、可操作、可验证的 Linux 执行环境。P0 用一个受控的 GTK 测试应用打通「发现窗口 → 获取控件 → 执行语义动作 → 独立捕获变化 → 客户端验证结果」。正式 Runtime 后续优先评估 Rust，P0 使用 Python 便于验证 AT-SPI 和 MCP 行为。

美国节点的执行从云机上的 ChatGPT 发起。接手时先验证当前 ChatGPT 能否调用这台云机的本机终端和文件工具，再核对 Linux 环境。Git 用来交接和同步仓库。云机上的 MCP 客户端从本机进程启动 `stdio` 服务。设备授权由用户在相应的官方入口完成。

以可启动的 Fedora 45 为环境前提。Windows Server 2025 作为 KVM 来宾时，先核实云服务商给这台实例提供的嵌套虚拟化能力。可用时，可用 Fedora Workstation 独立 VM 保留完整桌面，或用已验证的 Fedora WSL2 承载 P0 独立 Xvfb 桌面。WSL2 以发行版实际启动和版本字段验收，Workstation 以独立来宾和桌面实际启动验收。 [Fedora Workstation](https://fedoraproject.org/workstation/download/) · [Fedora WSL](https://fedoraproject.org/misc/) · [微软 WSL2 虚拟机要求](https://learn.microsoft.com/en-us/windows/wsl/faq#can-i-run-wsl-2-in-a-virtual-machine)

## 模块

| 目录 | 责任 |
| --- | --- |
| `runtime/` | 实例标识、配置、生命周期和运行状态 |
| `desktop/` | Xvfb、Xauthority、独立 D-Bus 会话、Openbox、虚拟显示截图及输入通道 |
| `adapters/` | GTK 测试应用以及对 AT-SPI 接口的薄封装 |
| `observer/` | AT-SPI 事件订阅、规范化、编号和有界缓冲 |
| `mcp/` | 官方 SDK 的 `stdio` 入口、参数校验、能力分发和结果转换 |
| `scripts/` | 可重复执行的依赖安装、桌面管理与环境采集 |
| `tests/`、`benchmarks/` | 真实 MCP 客户端复测、过程回收验证和延迟及资源采样 |
| `images/max/`、`images/standard/`、`images/nano/` | 后续的镜像规格入口，共用核心代码、MCP 契约和自动化测试 |

## 实例边界与进程

1. 启动脚本为实例分配唯一的 `instance_id`、空闲 X11 显示号和权限为 `0700` 的运行目录。分配显示号时持有锁，并等到 Xvfb 成功占用该显示，再启动后续进程。显示设为 1280×800、24 位色深，Xvfb 用 `-nolisten tcp` 和实例专属 Xauthority 文件。
2. 监督进程为所有子进程显式注入该实例的 `DISPLAY`、`XAUTHORITY` 和 `DBUS_SESSION_BUS_ADDRESS`，并从专用会话取得 AT-SPI 总线地址。清理继承的宿主图形会话变量。GTK 测试应用固定走 X11 后端。子进程使用当前测试用户，应用集合限定为该实例的 GTK 样例及必要组件。
3. 启动 Openbox、AT-SPI 监听器和 GTK 样例。分别以 X11 实际连接、窗口管理器就绪、监听器已订阅、应用进入 AT-SPI 树为就绪条件。启动产物保存实例状态、进程标识和就绪结果。实例就绪后客户端才提交测试。
4. 监听器单独运行，将控件事件写入有界缓冲。本机 MCP 进程通过实例目录内受权限保护的 Unix 域套接字获取事件。AT-SPI 调用只访问该实例；GTK 控件身份同时纳入事件和树的引用映射。
5. 停止时先停止接收新请求、取消待处理的等待，再依次回收应用、观察器、Openbox、D-Bus 和 Xvfb。对每个受管子进程核对 PID 和启动时间，有界等待后仅对本实例的进程组升级终止。启动失败沿用同一回收路径，最后核验对应 PID 和套接字已经消失。

运行时可复用的四个入口为 `desktop-start.sh`、`desktop-stop.sh`、`desktop-status.sh` 和 `desktop-screenshot.sh`。`status` 报告就绪、部分失败或已停止，并对关键进程与套接字做存活检查。自动化验收用 `trap` 在退出时停止其拥有的实例。若同一 Linux 用户运行多个实例，这一设计隔离各显示和总线。跨用户或多租户隔离需要另行验收。

## 读取、操作和证据流

| 场景 | 数据或控制路径 |
| --- | --- |
| 读取 | MCP 客户端 → `stdio` → MCP 服务 → 指定实例的 AT-SPI → 窗口、控件、状态和几何信息 |
| 语义操作 | MCP 服务检查目标实例、窗口、控件和能力，再调用 AT-SPI `Action` 或 `EditableText`，由客户端通过读回与事件验证结果 |
| 事件 | GTK 应用通过专用 AT-SPI 总线产生事件 → 独立监听器 → 按序号保存于有界缓冲 → `event.read` 或 `event.wait` |
| 坐标输入 | MCP 服务校验显示边界和目标窗口 → 用显式显示与授权环境调用 `xdotool` → 该 Xvfb 实例接收输入 |
| 图像 | 截图脚本访问该 Xvfb 实例，输出 PNG。MCP 客户端校验图像格式与尺寸，保存测试证据 |
| 证据 | 客户端调用摘要、事件 JSONL、PNG、进程回收与退出码按运行编号收集，测试数据使用合成文本 |

优先读取控件树和事件来验证行为。截图和坐标输入各自独立验收。语义验证可以在完全未调用截图和坐标输入工具的情况下运行。由确定性的客户端测试控制步骤、等待事件和回收进程，模型只需分析产物或接收异常。

完整接口、坐标约定和事件格式见 [MCP_CONTRACT.md](MCP_CONTRACT.md)。AT-SPI 坐标可查询性由后端实际能力决定。 [GNOME AT-SPI API](https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/index.html)

## 可验证的退出条件

- 两个实例同时运行时，实例 A 的语义调用、坐标输入和状态变化仅在实例 A 的树和事件流中出现。两个实例各自有独立 X11 授权与 D-Bus 会话。
- 验收脚本通过真实 MCP 客户端列出工具，实际执行读写及按钮调用，并以已知控件名称、读回值和事件内容断言结果。
- 事件观察独立于 MCP 查询，客户端在测试操作后暂停查询一段时间，随后按序号读回期间事件。
- 验收脚本在正常退出与故障退出后检查进程、锁和套接字归属及回收情况，保存退出码。宿主物理鼠标键盘的影响按验收记录另行实测。
- 基准测试需标识节点、运行版本、采样工具、并发度、稳定等待、样本量和失败数。至少分别记录空闲资源占用、控件树读取、语义操作到读回及操作到事件可查询的延迟。未完成测试的指标在 `BENCHMARK_BASELINE.md` 中标为待测。
