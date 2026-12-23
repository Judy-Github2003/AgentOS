# Environment Manager 2.1

## 发行版与快照

「检查全部环境」登记 WSL 全部发行版并检查正在运行的普通发行版。勾选一个或多个发行版后，「启动所选并检查」只启动这些发行版。Docker Desktop 内部发行版仅登记。安装目标必须正在运行，便于用户先检查目标身份和组件。

每行结果以组件 ID 与范围标识。快照记录扫描编号、探针版本、宿主、扫描前发行版状态、所选配置和发行版、检查与跳过清单、探针错误与能力证据。后续快照可以引用前一份快照，差异分别报告新增、移除、状态变化、未检查、配置跳过与探针不可用。

| 状态 | 含义 |
| --- | --- |
| 未检查（NOT_CHECKED） | 已登记的发行版本次未选中 |
| 按配置跳过（SKIPPED_BY_PROFILE） | 当前配置没有运行该检查 |
| 探针不可用（PROBE_UNAVAILABLE） | 会话缺少执行探针的条件 |
| 检查失败（CHECK_FAILED） | 探针已经运行，返回错误或无效输出 |
| 缺失（MISSING） | 检查确认对应文件或工具缺失 |

Mall 专用扫描标记其覆盖范围，未返回的非当前配置检查保持「按配置跳过」。Uprobe 环境检测分别显示 tracefs 与 perf PMU 存在性，事件验证使用独立的自有样例。

## WSL 安装授权

1. 选择已检查并正在运行的 Debian 或 Fedora，核对签名仓库与完整包事务预览。
2. 系统包计划需要勾选「以受控管理员权限执行此安装计划」。取消或关闭对话框会撤销计划。
3. Studio 将计划编号、WSL 注册标识、发行版版本、默认 UID、目录组件 ID、包名及固定版本绑定到进程内的 HMAC-SHA256 授权。密钥由系统随机源生成，启动后创建，离开 Studio 后失效。令牌用于完整性和相同计划识别，保存在内存中。
4. 接受计划后，Studio 重新核对发行版和签名仓库事务。固定的内嵌脚本使用选中发行版 root 执行已固定包版本，程序参数为预设静态命令和经过验证的包标记。用户无需输入 Linux 密码。受控安装开始和结束分别落盘，记录计划编号与事务摘要。
5. 安装后用发行版默认 UID 运行包版本及组件复验。任务保留已有系统包，事务需要升级、卸载或者改动已安装包时要求先重新分析。

由 Windows 用户请求选中发行版 root 的方式适用于 WSL。VMware、VirtualBox 和远端 Linux 的授权需要各自可验的机制。参见 [Microsoft 的 WSL 命令说明](https://learn.microsoft.com/windows/wsl/basic-commands#run-as-a-specific-user)。

## 实机复验

- Windows Studio 集成驱动使用预先停止的 AgentOS-Env-Debian025 与 AgentOS-Env-Fedora025，输出默认未检查清单、显式多选后的快照和按范围差异。
- Debian 非 root 原生测试使用 UID 1000、无 sudo 成员的固定夹具。同一软件包进行错误授权、显式拒绝后的重放与明确批准三个检查，随后使用真实包管理器数据库和自有 ELF 文件头读取核验。
- 工具管理写入当前用户的 environment-0.2.5 目录。Windows 找到 0.2.4 兼容版时只进行既有路径的只读探测。原分支的数据由原版本各自管理。

验收运行命令见 pilot/checks/studio.mjs 的 environment-v2.1 模式和 Studio Rust 的 nonroot_approved_transaction 独立实机测试。
