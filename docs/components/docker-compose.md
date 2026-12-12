# Docker / Compose

手册版本 0.2.4。

## 用途与边界

验证容器 CLI、daemon 套接字、项目名、镜像版本和独立数据卷。使用 Mall 专用 WSL 套接字复验。

## 支持范围与安装版本

有 Docker Engine 与对应 Compose 的 Linux guest；Windows 连接目标需显式确认。0.2.3 专用 Engine 验证过 26.1.5+dfsg1。

选择目标发行版的批准组件计划，镜像按 digest 固定。已有 Docker 由当前环境管理器维护；另一实验使用独立 socket 和数据根。

## 前置检查与权限

确认实验身份标记、socket、DockerRootDir 和 Compose 项目名。避免默认 context 指向正在使用的数据。

## 最小可运行示例

    docker --host unix:///run/agentos-mall/docker.sock version --format '{{.Server.Version}}'
    docker --host unix:///run/agentos-mall/docker.sock info --format '{{.DockerRootDir}}'
    docker --host unix:///run/agentos-mall/docker.sock compose version

## 预期结果与排查

lab socket 返回服务版本、专用数据根和 Compose 版本。权限或超时分别记录，错误根目录时暂停 Mall 操作。

## 性能与安全

记录启动时间、CPU、内存与各卷占用。消耗实验资源的操作保留项目名约束与独立数据保留策略。

## 许可证与再分发

Engine、Compose 工具、Desktop 和每个业务镜像按自身许可、基础镜像和镜像摘要单列。

## AgentOS 集成

校验专用项目和存储根，再启动试验。 [Mall 部署](../../lab/third-party/macrozheng-mall/README.md)

## 证据状态

**locally-tested**。0.2.3 专用 Engine、Compose、隔离网络和数据卷实测；0.2.4 故障专项使用另建实验状态。

[上游文档](https://docs.docker.com/reference/cli/docker/) · [补充上游资料](https://docs.docker.com/compose/how-tos/project-name/)
