# WSL2 / 多发行版

手册版本 0.2.4。

## 用途与边界

枚举 Windows 的 WSL 发行版，再按目标读取实际发行版、内核、身份和组件环境。

## 支持范围与安装版本

Windows x64 与所装的 WSL 版本；Debian、Fedora、Ubuntu 等由 /etc/os-release 标识。0.2.3 实机记录 WSL 3.0.5.0。

由用户按 Microsoft 路径启用需要的系统功能并安排重启。已有停止中的发行版在用户明确选择包含它的扫描范围后启动探测，Docker 内部发行版仅登记。

## 前置检查与权限

先读列表、状态与版本，之后确认目标名称与是否正在运行。记录 WSL kernel 与发行版版本两个维度。

## 最小可运行示例

    wsl.exe --version
    wsl.exe --list --verbose
    wsl.exe --list --running --quiet

## 预期结果与排查

出现发行版名称、运行状态和 WSL 版本。列表与来宾执行不一致时看名称、启动状态及权限。

## 性能与安全

记录 WSL 首次启动和已运行 guest 的探测耗时。保持已有虚拟磁盘与发行版注册，安装只走选定目标。

## 许可证与再分发

WSL 服务与组件保留 Microsoft 及仓库声明。发行版与 Linux 内核的许可分别记录。

## AgentOS 集成

环境与组件页使用枚举、按发行版扫描和快照差异。 [Guest Probe](../../offline/studio/environment/guest-probe.sh)

## 证据状态

**locally-tested**。0.2.3 Mall 专用 WSL2 和环境诊断实测。本轮细化逐发行版结果从环境快照读取。

[上游文档](https://learn.microsoft.com/en-us/windows/wsl/basic-commands)
